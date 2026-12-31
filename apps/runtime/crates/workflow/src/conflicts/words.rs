//! What a round of a lead resolving a conflict is about, and what is said of it: to the lead, as it is asked, and to the
//! person (`Conflict`, `noteFor`, `fixNoteFor`, `whereLine`, packages/runtime/src/workflow/conflicts/conflicts.ts).

use althar_record::fields;
use althar_record::json::Json;

/// How many times the lead is asked before a conflict goes back to the person: to resolve it, or to fix the checks that failed
/// on what Althar pushed.
pub const ATTEMPTS: i64 = 2;

/// What conflicts in one of the task's repositories, and where things stood as the lead was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The repository, by its slug, and by its name.
    pub repository: String,
    pub name: String,
    /// The branch it conflicts with, and what the lead merges for it: `main` here, `origin/main` for a pull request.
    pub branch: String,
    pub reference: String,
    /// Where that branch was, and the task's own, when the lead was asked.
    pub target: String,
    pub from: String,
    /// For a pull request: what its host had of the branch then, where it said.
    pub pushed: Option<Option<String>>,
    pub files: Vec<String>,
}

impl Conflict {
    pub fn json(&self) -> Json {
        fields! {
            "repository" => self.repository.as_str(),
            "name" => self.name.as_str(),
            "branch" => self.branch.as_str(),
            "ref" => self.reference.as_str(),
            "target" => self.target.as_str(),
            "from" => self.from.as_str(),
            "pushed" if self.pushed.clone(),
            "files" => self.files.clone(),
        }
    }

    /// None where it isn't as one is kept.
    pub fn read(json: &Json) -> Option<Self> {
        let text = |name: &str| json.text_of(name).map(str::to_owned);
        let Some(Json::List(files)) = json.get("files") else {
            return None;
        };
        let file = |one: &Json| match one {
            Json::Text(file) => Some(file.clone()),
            _ => None,
        };
        Some(Self {
            repository: text("repository")?,
            name: text("name")?,
            branch: text("branch")?,
            reference: text("ref")?,
            target: text("target")?,
            from: text("from")?,
            pushed: json.get("pushed").map(|_| text("pushed")),
            files: files.iter().map(file).collect::<Option<_>>()?,
        })
    }
}

/// The conflicts of a round, as its record keeps them; none where they don't read.
pub fn conflicts_in(kept: &str) -> Option<Vec<Conflict>> {
    let Ok(Json::List(all)) = Json::parse(kept) else {
        return None;
    };
    all.iter().map(Conflict::read).collect()
}

/// Checks that failed on a pull request as it was when a round began, or on what Althar pushed for one, its lead's to fix: which,
/// and the ends of their logs where Althar read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FailedChecks {
    pub failing: Vec<String>,
    pub logs: Vec<String>,
}

/// The pull request a round is on, by name: one merging here has none, so it is only ever asked of a round on one.
pub fn change_of(place: Option<&str>) -> &str {
    place.unwrap_or("the pull request")
}

/// The files it conflicts in, as the person reads it: the one by its path, or how many.
fn counted(files: &[String]) -> String {
    match files {
        [one] => one.clone(),
        several => format!("{} files", several.len()),
    }
}

/// Where it conflicts, in a line: "main, in README.md", "main, in 4 files", or for several "the default branch in 2
/// repositories".
pub fn where_line(conflicts: &[Conflict]) -> String {
    match conflicts {
        [one] => format!("{}, in {}", one.branch, counted(&one.files)),
        several => format!("the default branch in {} repositories", several.len()),
    }
}

/// Checks that failed, as a line says it: "test failed", "3 checks failed".
pub fn checks_failed(failing: &[String]) -> String {
    match failing {
        [one] => format!("{one} failed"),
        several => format!("{} checks failed", several.len()),
    }
}

const MERGE: &str = "Merge, don't rebase: a branch that was pushed can't be rewritten.";
const COMMIT_FIRST: &str = "Commit the merge as soon as the conflicts are settled and the quick checks pass, before you run the \
    full test suites: don't end your turn with the merge uncommitted, or while you wait on something running in the background.";
const STUCK: &str = "If you can't settle a conflict, or the quick checks fail and you can't fix them, don't commit the merge: \
    undo it with git merge --abort, and say why.";

/// The last time it was asked, and why it isn't resolved yet.
#[derive(Clone, Copy, Debug)]
pub struct Again<'a> {
    pub failure: &'a str,
    /// Where all that is left is to commit the merge.
    pub uncommitted: &'a [Conflict],
}

fn joined<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let said: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    said.join(" ")
}

/// What the lead is asked. Merging here, the note the person sends with "Ask the lead to resolve it", in the same words; for a
/// pull request (`place`), the branch Althar fetched for it, and that Althar pushes the merge. Either way, to commit the merge
/// before anything slow and before it ends its turn, and what to do when it can't. Asked once more where all that was left was
/// to commit the merge, it is told so, rather than asked to resolve it again. Where the pull request's checks had failed too, the
/// lead is asked to fix them in the same go, in the one commit on top of the merge Althar pushes with it.
pub fn note_for(
    conflicts: &[Conflict],
    place: Option<&str>,
    again: Option<Again<'_>>,
    failed: Option<&FailedChecks>,
) -> String {
    let follow_up = match place {
        None => "If the full tests then find something, fix it in a follow-up commit on top of the merge.".to_owned(),
        Some(change) => format!(
            "If the full tests then find something, fix it in one follow-up commit on top of the merge, and commit nothing else on top of it: Althar pushes the merge and that fix to {change}. Don't push it yourself."
        ),
    };
    let after = match place {
        None => "Then say it's ready to merge again.",
        Some(_) => "",
    };
    // Everything is settled, and the merge only needs committing: say so plainly, not the whole ask again.
    if let Some(Again { uncommitted, .. }) = again.filter(|again| !again.uncommitted.is_empty()) {
        let names: Vec<&str> = uncommitted.iter().map(|one| one.name.as_str()).collect();
        let named = names.join(" and ");
        let resolved = match (uncommitted.len(), conflicts.len()) {
            (1, 1) => "Your merge is resolved but not committed: commit it.".to_owned(),
            (1, _) => format!("Your merge in {named} is resolved but not committed: commit it."),
            _ => format!("Your merges in {named} are resolved but not committed: commit each."),
        };
        let waiting = "Don't end your turn with the merge uncommitted, or while you wait on something running in the background.";
        return joined([resolved.as_str(), waiting, MERGE, &follow_up, after]);
    }
    let asked = match (conflicts, place) {
        ([one], None) => format!(
            "{} has moved on, and merging this task's branch into it conflicts in {}. Bring the branch up to date: merge {} into it, settle each conflict so both sides' changes hold, run the quick checks, and commit the merge.",
            one.branch,
            one.files.join(", "),
            one.reference
        ),
        ([one], Some(change)) => format!(
            "{} has moved on, and {change} conflicts with it in {}. Bring the branch up to date: merge {} into it, which Althar has fetched, settle each conflict so both sides' changes hold, run the quick checks, and commit the merge.",
            one.branch,
            one.files.join(", "),
            one.reference
        ),
        (several, _) => {
            let each = several.iter().map(|one| {
                format!(
                    "in {}, {} conflicts in {}",
                    one.name,
                    one.branch,
                    one.files.join(", ")
                )
            });
            format!(
                "The default branches have moved on, and merging this task's branches into them conflicts: {}. Bring each branch up to date: merge its default branch into it, settle each conflict so both sides' changes hold, run the quick checks, and commit the merge.",
                each.collect::<Vec<_>>().join("; ")
            )
        }
    };
    let not_yet = again.map(|again| {
        format!(
            "The conflict isn't resolved yet: {} Try once more.",
            again.failure
        )
    });
    let asking = joined([
        not_yet.as_deref().unwrap_or_default(),
        &asked,
        MERGE,
        COMMIT_FIRST,
        &follow_up,
        after,
        STUCK,
    ]);
    let (Some(failed), Some(change)) = (failed.filter(|failed| !failed.failing.is_empty()), place)
    else {
        return asking;
    };
    let branch = conflicts
        .first()
        .map_or("the default branch", |one| one.branch.as_str());
    let mut parts = vec![
        asking,
        format!(
            "{change}'s checks failed too: {}.",
            failed.failing.join(", ")
        ),
    ];
    parts.extend(failed.logs.iter().cloned());
    parts.push(format!(
        "Once the merge is committed, work out what broke them. Where this change broke them, fix it in that one follow-up commit on top of the merge, with whatever the full tests find. Where one fails the same way on {branch}'s latest commit (read_default_branch_checks shows its checks), or failed by chance, change nothing for it and say so. Read more with read_checks (tail, search, full log file, annotations and artifacts)."
    ));
    parts.join("\n\n")
}

/// What the lead is asked when the pull request's checks fail on what Althar pushed for it: in the words failed checks always
/// come in, saying what Althar pushes this time.
pub fn fix_note_for(place: Option<&str>, failed: &FailedChecks) -> String {
    let change = change_of(place);
    let mut parts = vec![format!(
        "Checks failed on the merge Althar pushed to {change}: {}.",
        failed.failing.join(", ")
    )];
    parts.extend(failed.logs.iter().cloned());
    parts.push(
        "Read more with read_checks: list jobs, read a tail or search, or compare ref main."
            .to_owned(),
    );
    parts.push(format!(
        "Fix what broke and commit the fix as one commit on top of the merge, with nothing else: Althar pushes it to {change} too. Don't push it yourself. If it isn't the task's to fix, commit nothing and say why."
    ));
    parts.join("\n\n")
}

/// What stands in the way of a repository's conflict being resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub why: String,
    /// Every file is settled; the merge only needs committing.
    pub uncommitted: bool,
}

impl Left {
    pub fn why(why: impl Into<String>) -> Self {
        Self {
            why: why.into(),
            uncommitted: false,
        }
    }

    pub(super) fn unmerged(files: &[String]) -> Self {
        let conflict = if files.len() == 1 {
            "conflicts"
        } else {
            "conflict"
        };
        Self::why(format!("{} still {conflict}.", counted(files)))
    }

    pub(super) fn marked(files: &[String]) -> Self {
        let (have, them) = match files.len() {
            1 => ("has", "it"),
            _ => ("have", "them"),
        };
        Self::why(format!(
            "{} still {have} conflict markers in {them}.",
            counted(files)
        ))
    }
}
