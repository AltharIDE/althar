//! What the person does of what a review after a merge found: Fix it, which hands the findings to the task's lead in a turn whose
//! fix goes out as a new change after the merged one, or Leave it, which closes them, readable in the thread.

use std::fmt::Write as _;

use althar_connectors::json::Num;
use althar_kit::errors::{ErrorCode, MergeReviewRefusedWhy};
use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::descriptions::DESCRIPTION_SHAPE;
use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_store::cards::touch_task;
use althar_rt_store::{ActError, content};

use super::record::{Row, row_of, rows_of, say, set_state, thread_of};
use super::{Inner, MergeReviews, Ships};
use crate::changes::follow_up_words::{Answered, answers_of};

pub(super) fn refused(why: MergeReviewRefusedWhy) -> ActError {
    ErrorCode::MergeReviewRefused { why }.into()
}

/// The findings, numbered, as the lead is handed them.
fn listed(findings: &[Answered]) -> String {
    let mut said = String::new();
    for (index, finding) in findings.iter().enumerate() {
        if index > 0 {
            said.push('\n');
        }
        let title = finding.title.as_deref().filter(|title| !title.is_empty());
        let title = title.map_or(String::new(), |title| format!(" {title}"));
        let at = |file: &String| match &finding.line {
            Some(Num(line)) => format!(" ({file}:{})", Json::Number(*line).text()),
            None => format!(" ({file})"),
        };
        let at = finding.file.as_ref().map_or(String::new(), at);
        let (severity, claim) = (&finding.severity, &finding.claim);
        let _ = write!(said, "{}. [{severity}]{title}{at}\n   {claim}", index + 1);
    }
    said
}

/// What the lead is told as the person says Fix it: the findings, and what its fix goes out as. It opens as a new pull request
/// after the merged one, so the lead is asked for that one's title and description now, as a first one's is: what its reviewer
/// reads is this pull request, not the task.
fn fix_brief(merged: &str, findings: &str) -> String {
    [
        format!("Fix what the review after {merged} merged found. {merged} merged already: commit your fix on the task's branch, and it goes out as a new pull request after it once your turn is over."),
        findings.to_owned(),
        format!("Then call finish_step, once it is committed, with your summary and what the task has built in `built`, and for that new pull request: in `title`, what it does in a few words, the way a title reads (not the task's title, which says what {merged} did); and in `descriptions`, its description, for whoever reviews it on the code host. {DESCRIPTION_SHAPE} Here that means: why it exists (the finding it answers, naming {merged} so the host links it), what changed, and what stays the same. Althar puts \"After {merged}:\" before your title itself."),
    ]
    .join("\n\n")
}

fn count_of(findings: &[Answered]) -> String {
    let count = findings.len();
    format!("{count} finding{}", if count == 1 { "" } else { "s" })
}

/// A finding as its pull request says what it answers.
fn finding_json(finding: &Answered) -> Json {
    fields! {
        "severity" => &finding.severity,
        "file" => finding.file.clone(),
        "line" => finding.line.map(|Num(line)| line),
        "claim" => &finding.claim,
        "title" if finding.title.clone(),
    }
}

/// A review moved from where the person saw it; refused where it isn't there any more.
fn moved(
    writing: &Writing<'_>,
    url: &str,
    (from, to): (&'static str, &'static str),
) -> Result<(), ActError> {
    let now = writing.read(|connection| row_of(connection, url).map_err(ActError::from))?;
    if now.is_none_or(|now| now.state != from) {
        return Err(refused(MergeReviewRefusedWhy::NoneWaiting));
    }
    set_state(writing, url, (to, None))
}

impl MergeReviews {
    /// Fix it: the findings go to the task's lead as the person's word, and once its turn is over its fix goes out, as
    /// `ships` has it, the task's next pull request. A settled task's lead has gone, and starts again for this.
    pub async fn fix(
        &self,
        task_id: &str,
        url: Option<&str>,
        ships: Ships,
    ) -> Result<(), ActError> {
        let inner = &self.0;
        let (row, thread) = inner.waiting(task_id, url).await?;
        let thread = thread.ok_or_else(|| refused(MergeReviewRefusedWhy::NoLead))?;
        let findings = answers_of(Some(&row.findings));
        let taken = inner.moves(&row, "found", "fixing");
        taken.await?;
        let input = match inner.tells(&row, &thread, &findings).await {
            Ok(input) => input,
            Err(error) => {
                // What their lead never had still waits on the person.
                inner.moves(&row, "fixing", "found").await?;
                return Err(error);
            }
        };
        inner.fixing().insert(input, ships);
        if inner.sessions.on(&thread).is_none()
            && let Err(error) = Box::pin(inner.sessions.start_last(&thread)).await
        {
            tracing::warn!(%error, thread, "The lead of a fix after a merge didn’t start");
        }
        let (count, words) = (count_of(&findings), row.words());
        let of = row.clone();
        let saying = inner.write(move |writing| {
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("Fix it: the lead takes the {count} after {words} merged, and its fix goes out after it."),
                "description" => Json::Null,
                // What the lead was given, for the pull request its fix opens to say what it answers.
                "fixing" => fields! {
                    "url" => of.url.as_str(),
                    "findings" => Json::List(findings.iter().map(finding_json).collect()),
                },
            );
            say(writing, &of, &said)?;
            touch_task(writing, &of.task_id)
        });
        saying.await
    }

    /// Leave it: the findings close, and stay in the thread.
    pub async fn leave(&self, task_id: &str, url: Option<&str>) -> Result<(), ActError> {
        let inner = &self.0;
        let (row, _) = inner.waiting(task_id, url).await?;
        let findings = answers_of(Some(&row.findings));
        // With its line: closed without it, pressed again there would be none waiting.
        let saying = inner.write(move |writing| {
            moved(writing, &row.url, ("found", "left"))?;
            let (count, words) = (count_of(&findings), row.words());
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("Left the {count} after {words} merged."),
                "description" => Json::Null,
            );
            say(writing, &row, &said)?;
            touch_task(writing, &row.task_id)
        });
        saying.await
    }
}

impl Inner {
    /// The task's review whose findings wait on the person, the one asked for, else the latest; and the task's thread.
    async fn waiting(
        &self,
        task_id: &str,
        url: Option<&str>,
    ) -> Result<(Row, Option<String>), ActError> {
        let (task, url) = (task_id.to_owned(), url.map(str::to_owned));
        let read = self.read(move |connection| {
            let mut found = rows_of(connection, &task)?.into_iter();
            let asked =
                |row: &Row| row.state == "found" && url.as_ref().is_none_or(|url| *url == row.url);
            let found = found.rfind(asked);
            Ok((found, thread_of(connection, &task)?))
        });
        let (row, thread) = read.await?;
        let row = row.ok_or_else(|| refused(MergeReviewRefusedWhy::NoneWaiting))?;
        Ok((row, thread))
    }

    /// Moves a review from where the person saw it: answered twice at once, the second finds nothing waiting.
    async fn moves(&self, row: &Row, from: &'static str, to: &'static str) -> Result<(), ActError> {
        let url = row.url.clone();
        self.write(move |writing| moved(writing, &url, (from, to)))
            .await
    }

    /// Tells the lead what to fix, as the person: the message's id.
    async fn tells(
        &self,
        row: &Row,
        thread: &str,
        findings: &[Answered],
    ) -> Result<String, ActError> {
        let payload = Self::threads_payload(thread, "afterMerge", &row.url);
        let envelope = self.sends(payload, self.instance.person_id.clone()).await?;
        let body = fix_brief(&row.words(), &listed(findings));
        let message = Message {
            sender: Sender::Window,
            ..Message::of(envelope, thread, &body)
        };
        Ok(self.sessions.send(message).await?.input_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_are_numbered_with_where_they_are() {
        let kept = r#"[{"severity":"major","file":"a.ts","line":3,"claim":"It drops one.","title":"Drops one"},
          {"severity":"nit","file":null,"line":null,"claim":"A name."}]"#;
        let findings = answers_of(Some(kept));
        assert_eq!(
            listed(&findings),
            "1. [major] Drops one (a.ts:3)\n   It drops one.\n2. [nit]\n   A name."
        );
        assert_eq!(count_of(&findings), "2 findings");
        assert_eq!(
            finding_json(&findings[1]).text(),
            r#"{"severity":"nit","file":null,"line":null,"claim":"A name."}"#
        );
    }
}
