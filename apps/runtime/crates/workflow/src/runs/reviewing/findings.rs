//! What a review found, as its run has it (`openFindings`, `unexplained`, `openToSettle` and `settling`,
//! packages/runtime/src/workflow/runs/runs.ts).

use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row};
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

use crate::runs::record::Run;

/// A finding the lead hasn't settled, or set aside with no word why.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::runs) struct Found {
    pub id: String,
    pub severity: String,
    pub claim: String,
    pub file: Option<String>,
    pub line: Option<f64>,
}

const FOUND: &str = "SELECT f.id, f.severity, f.location, f.claim FROM findings f JOIN node_attempts a ON a.id = f.review_attempt_id
    JOIN nodes n ON n.id = a.node_id WHERE n.execution_id = ?1";

fn found(row: &Row<'_>) -> althar_record::rusqlite::Result<Found> {
    let location: String = row.get(2)?;
    let location = Json::parse(&location).unwrap_or(Json::Null);
    Ok(Found {
        id: row.get(0)?,
        severity: row.get(1)?,
        claim: row.get(3)?,
        file: location.text_of("file").map(str::to_owned),
        line: match location.get("line") {
            Some(Json::Number(line)) => Some(*line),
            _ => None,
        },
    })
}

/// The run's findings the lead hasn't settled.
pub(in crate::runs) fn open_findings(
    connection: &Connection,
    run: &Run,
) -> Result<Vec<Found>, ReadError> {
    let open = format!("{FOUND} AND f.state = 'open' ORDER BY f.created_at");
    rows(connection, &open, [&run.execution], found)
}

/// How many of the run's findings one settle left unsettled: open still, or set aside with no reason given.
pub(in crate::runs) fn unsettled(
    connection: &Connection,
    run: &Run,
    attempt_id: &str,
) -> Result<usize, ReadError> {
    let unexplained = format!(
        "{FOUND} AND f.state = 'set_aside' AND f.settled_in_attempt_id = ?2 AND (f.response IS NULL OR trim(f.response) = '')"
    );
    let of = [run.execution.as_str(), attempt_id];
    let unexplained = rows(connection, &unexplained, of, found)?;
    Ok(open_findings(connection, run)?.len() + unexplained.len())
}

impl Found {
    fn words(&self) -> String {
        let at = match (&self.file, self.line) {
            (None, _) => String::new(),
            (Some(file), None) => format!(" {file}"),
            (Some(file), Some(line)) => format!(" {file}:{}", Json::from(line).text()),
        };
        format!("- {} [{}]{at}: {}", self.id, self.severity, self.claim)
    }
}

/// What the lead is told to settle a review's findings.
pub(in crate::runs) fn settling(findings: &[Found]) -> String {
    let findings: Vec<String> = findings.iter().map(Found::words).collect();
    format!(
        "The review found:\n\n{}\n\nSettle each: fix what holds, and set aside what doesn't, with a reason. Then call finish_step with a summary, and in `findings` what became of each, by its id: fixed, with what changed in a line of plain words and the commit that fixed it, or set_aside, with why in a line. The pull request lists both. If settling changes the work, say again in `built` what the task has built, as it now stands, and, where it changes what the pull request's description says, give that again in `descriptions`.",
        findings.join("\n")
    )
}
