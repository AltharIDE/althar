//! What a push does that the rules keep for the person.

use crate::context::{Kept, RuleContext, RuleId};
use crate::js::pattern::patterns;

pub(crate) const OPTIONS_WITH_VALUE: [&str; 5] =
    ["--repo", "-o", "--push-option", "--receive-pack", "--exec"];

patterns! {
    HARMLESS = new(r"^(-u|--set-upstream|-n|--dry-run|-v|--verbose|-q|--quiet|--progress|--no-progress|--no-verify|--verify|--atomic|--no-atomic|--porcelain|--ipv4|--ipv6|-4|-6|--thin|--no-thin|--signed(=.*)?|--no-signed|--recurse-submodules=.*|--no-recurse-submodules|--no-force-with-lease|--no-force-if-includes|--no-tags|--no-follow-tags)$");
    FORCES = new(r"^(-f|--force|--force-with-lease(=.*)?|--force-if-includes)$");
    /// `-f` among short flags written together.
    FORCES_IN_CLUSTER = new(r"^-[a-z]*f[a-z]*$");
}

const FORCE: &str = "A force push always asks: it can throw away commits on the remote.";
const TAGS: &str = "Pushing tags always asks; they often start a release.";
const EVERY_BRANCH: &str = "Pushing every branch always asks.";
const WHICH: &str = "Althar can't tell which branch this pushes, so it asks.";

/// A branch a push changes on the remote.
struct Destination {
    branch: String,
    deletes: bool,
}

/// What a push does that the rules keep for the person: every kind it is; none where it goes only where the task may push.
pub(crate) fn push_kinds(args: &[String], context: &RuleContext) -> Vec<Kept> {
    let mut found = Vec::new();
    let mut positional: Vec<&str> = Vec::new();
    let mut deleting = false;
    let mut index = 0;
    while let Some(arg) = args.get(index).map(String::as_str) {
        index += 1;
        if !arg.starts_with('-') || arg == "-" {
            positional.push(arg);
            continue;
        }
        if FORCES.test(arg) || FORCES_IN_CLUSTER.test(arg) {
            found.push(Kept::new(FORCE, RuleId::ForcePush).lasting());
            continue;
        }
        match arg {
            // A mirror makes the remote's branches the same as here: it forces them, and deletes those not here.
            "--mirror" => found.extend([
                Kept::new(EVERY_BRANCH, RuleId::ManyBranches),
                Kept::new(
                    "A mirror push forces every branch, which always asks: it can throw away commits on the remote.",
                    RuleId::ForcePush,
                )
                .lasting(),
                Kept::new(
                    "A mirror push deletes the remote's branches that aren't here, which always asks: their commits may be nowhere else.",
                    RuleId::DeleteBranch,
                )
                .lasting(),
            ]),
            "--all" | "--branches" => found.push(Kept::new(EVERY_BRANCH, RuleId::ManyBranches)),
            "--tags" | "--follow-tags" => found.push(Kept::new(TAGS, RuleId::ManyBranches)),
            "--prune" => found.push(
                Kept::new(
                    "A push that deletes remote branches always asks: their commits may be nowhere else.",
                    RuleId::DeleteBranch,
                )
                .lasting(),
            ),
            "-d" | "--delete" => deleting = true,
            arg if OPTIONS_WITH_VALUE.contains(&arg) => index += 1,
            arg => {
                let valued = OPTIONS_WITH_VALUE.iter().any(|option| {
                    arg.strip_prefix(option)
                        .is_some_and(|rest| rest.starts_with('='))
                });
                if !valued && !HARMLESS.test(arg) {
                    found.push(
                        Kept::unclear(format!(
                            "Althar can't tell what `{arg}` does to a push, so it asks."
                        ))
                        .lasting(),
                    );
                }
            }
        }
    }
    let refspecs = positional.get(1..).unwrap_or(&[]);
    let mut destinations: Vec<Destination> = Vec::new();
    // `--tags` alone pushes the tags and no branch, whichever is checked out.
    if refspecs.is_empty() && (deleting || !args.iter().any(|arg| arg == "--tags")) {
        if deleting {
            found.push(
                Kept::unclear("Althar can't tell which branch this deletes, so it asks.").lasting(),
            );
        } else if let Some(branch) = &context.current_branch {
            destinations.push(Destination {
                branch: branch.clone(),
                deletes: false,
            });
        } else {
            found.push(Kept::unclear(WHICH).lasting());
        }
    }
    for written in refspecs {
        // A forced refspec still goes somewhere, which counts too.
        let refspec = match written.strip_prefix('+') {
            Some(refspec) => {
                found.push(Kept::new(FORCE, RuleId::ForcePush).lasting());
                refspec
            }
            None => written,
        };
        if refspec.contains('*') {
            found.push(Kept::new(
                "A push to a pattern of branches always asks.",
                RuleId::ManyBranches,
            ));
            continue;
        }
        let (source, named) = match refspec.rsplit_once(':') {
            Some((_, "")) => {
                found.push(Kept::new(
                    "A push of matching branches always asks.",
                    RuleId::ManyBranches,
                ));
                continue;
            }
            Some((source, named)) => (Some(source), named),
            None => (None, refspec),
        };
        let destination = if named == "HEAD" {
            let Some(branch) = &context.current_branch else {
                found.push(Kept::unclear(WHICH).lasting());
                continue;
            };
            branch
        } else {
            named
        };
        if destination.starts_with("refs/tags/") {
            found.push(Kept::new(TAGS, RuleId::ManyBranches));
            continue;
        }
        let branch = destination.strip_prefix("refs/heads/");
        if branch.is_none() && destination.starts_with("refs/") {
            found.push(
                Kept::unclear(format!(
                    "Althar can't tell what `{destination}` is, so it asks."
                ))
                .lasting(),
            );
            continue;
        }
        destinations.push(Destination {
            branch: branch.unwrap_or(destination).to_owned(),
            deletes: deleting || source == Some(""),
        });
    }
    let mains = context
        .default_branches
        .as_deref()
        .unwrap_or(std::slice::from_ref(&context.default_branch));
    for Destination { branch, deletes } in destinations {
        if mains.contains(&branch) {
            let reason = if deletes {
                format!("Deleting {branch} always asks: everyone's work starts from it.")
            } else {
                format!(
                    "A push to {branch} always asks: once others have it, it can't be taken back."
                )
            };
            found.push(Kept::new(reason, RuleId::DefaultBranch).lasting());
        } else if deletes && context.task_branch.as_ref() != Some(&branch) {
            found.push(
                Kept::new(
                    format!(
                        "Deleting {branch}, which isn't this task's branch, always asks: its commits may be nowhere else."
                    ),
                    RuleId::DeleteBranch,
                )
                .lasting(),
            );
        }
    }
    found
}
