//! A pull request's checks run again as an agent asks (`rerunChecks`, packages/runtime/src/workflow/pullRequests/
//! coordinatorPullRequests.ts; `rerunCheck`, workflow/changes/changeLeadTools.ts): the one named, or each that failed. A check
//! its host can't run again from here is said so, with its page.

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{Check, CheckState, CodeHost, Repository};
use althar_kit::js::trim;

use crate::failed::Failed;
use crate::outward::lost;

/// Which checks are run again.
pub(crate) enum Chosen {
    Run(Vec<Check>),
    /// There's nothing to run again, and why.
    Nothing(String),
}

fn runs(check: &Check) -> bool {
    matches!(check.state, CheckState::Queued | CheckState::Running)
}

/// Those meant on `name`: the one asked for, whatever became of it, else each that failed.
pub(crate) fn chosen(all: Vec<Check>, name: &str, asked: Option<&str>) -> Result<Chosen, Failed> {
    if let Some(asked) = asked.filter(|asked| !trim(asked).is_empty()) {
        let wanted = trim(asked).to_lowercase();
        let Some(one) = all.iter().find(|check| check.name.to_lowercase() == wanted) else {
            let names: Vec<_> = all.iter().map(|check| check.name.as_str()).collect();
            let names = match names.is_empty() {
                true => "none".to_owned(),
                false => names.join(", "),
            };
            let words = format!("{name} has no check called \"{asked}\". Its checks: {names}.");
            return Err(Failed::Refused(words.into()));
        };
        if runs(one) {
            let still = match one.state {
                CheckState::Queued => "waiting to run",
                _ => "running",
            };
            return Ok(Chosen::Nothing(format!(
                "{} on {name} is still {still}, so there's nothing to run again yet.",
                one.name
            )));
        }
        return Ok(Chosen::Run(vec![one.clone()]));
    }
    let more = match all.iter().any(runs) {
        true => ", and some still run",
        false => "",
    };
    let failed = all
        .into_iter()
        .filter(|check| check.state == CheckState::Failed);
    let failed: Vec<_> = failed.collect();
    if failed.is_empty() {
        return Ok(Chosen::Nothing(format!(
            "None of {name}'s checks failed{more}, so there's nothing to run again. Name one with check to run it again all the same."
        )));
    }
    Ok(Chosen::Run(failed))
}

/// What a host did with each it was asked to run again.
#[derive(Default)]
pub(crate) struct Tried {
    pub again: Vec<Check>,
    /// Those it may run again: its answer was lost.
    unknown: Vec<(Check, ConnectorFailed)>,
    /// Those it can't run again from here: another service's.
    elsewhere: Vec<Check>,
    /// Those it wouldn't, with why.
    refused: Vec<(Check, ConnectorFailed)>,
}

/// How what became of them is said, to who asked.
pub(crate) struct Saying<'a> {
    /// Those it runs again, by their names, and whether that is one.
    pub again: &'a dyn Fn(&str, bool) -> String,
    /// Why one can't be run again here.
    pub why: &'a str,
    /// What is said of one with no page of its own.
    pub pageless: &'a str,
    /// The host's refusal of one, before its name.
    pub refused: &'a str,
}

/// Asks a host to run each again, one after another: one it won't keeps none of the others from it.
pub(crate) async fn run_again(
    (host, repository): (&dyn CodeHost, &Repository),
    checks: Vec<Check>,
) -> Tried {
    let mut tried = Tried::default();
    for check in checks {
        match host.rerun(repository, &check).await {
            Ok(true) => tried.again.push(check),
            Ok(false) => tried.elsewhere.push(check),
            Err(failed) if lost(&failed) => tried.unknown.push((check, failed)),
            Err(failed) => tried.refused.push((check, failed)),
        }
    }
    tried
}

impl Tried {
    /// Those that run again, or may.
    pub fn may_run(&self) -> Vec<Check> {
        let unknown = self.unknown.iter().map(|(check, _)| check);
        self.again.iter().chain(unknown).cloned().collect()
    }

    pub fn said(&self, says: &Saying<'_>) -> String {
        let mut lines = Vec::new();
        if !self.again.is_empty() {
            let names: Vec<_> = self.again.iter().map(|check| check.name.as_str()).collect();
            lines.push((says.again)(&names.join(", "), names.len() == 1));
        }
        for (Check { name, .. }, failed) in &self.unknown {
            let said = &failed.message;
            lines.push(format!(
                "Althar couldn't tell whether {name} runs again: {said}. Read it with read_checks before you ask for it again."
            ));
        }
        for Check { name, url, .. } in &self.elsewhere {
            let page = match url {
                None => says.pageless.to_owned(),
                Some(url) => format!("The person can run it again from its page: {url}"),
            };
            lines.push(format!(
                "{name} can't be run again here: {}. {page}",
                says.why
            ));
        }
        for (check, failed) in &self.refused {
            let (name, said) = (&check.name, &failed.message);
            lines.push(format!("{} {name} again: {said}", says.refused));
        }
        lines.join("\n\n")
    }
}
