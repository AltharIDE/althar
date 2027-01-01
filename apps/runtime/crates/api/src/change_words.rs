//! What is said where a task's change can't be shipped, merged, opened or pushed (`codeWords`,
//! packages/contracts/src/versions/errorWords.ts).

use althar_connectors::products::info_of;
use althar_git::redact::redacted;
use althar_kit::errors::{
    AttachRefusedWhy, ChangeRefusedWhy, ErrorCode as Code, MergeRefusal, NotInWorkspaceWhy,
    OpenRefusal, PushRefusal, ScreenshotsRefusedWhy, ShipRefusal,
};
use althar_kit::js::{patterns, trim};
use althar_rt_workflow::failed::{PushRefused, RefusedBy, SignInRefused};
use althar_words::args::{Attach, Merge, Push};
use althar_words::words;

use crate::git_words::sentence;

patterns! {
    /// A host's own line, where it is about writing.
    WRITING = any_case(r"write access|permission to \S+ denied|not allowed to push");
}

/// The code of a push that was refused, with only what its words say: what the remote said, for one it refused, or its push
/// address; the host by name, where the person's own git pushed there. Every fact is without the secrets git may have said.
pub fn push_refused(refused: &PushRefused) -> Code {
    use PushRefusal as Why;
    let some = |said: bool, text: &Option<String>| {
        let text = text.as_deref().filter(|_| said).map(redacted);
        text.filter(|text| !text.is_empty())
    };
    // Pushed with a connection's sign-in and refused: whose, and what its host's tokens need, which only its workspace says.
    let why = match (refused.why, &refused.sign_in) {
        (Why::Forbidden, Some(_)) => Why::SignInForbidden,
        (Why::Denied, Some(_)) => Why::SignInDenied,
        (why, _) => why,
    };
    let says_said = matches!(why, Why::Refused | Why::NoPushAddress);
    let says_host = matches!(
        why,
        Why::Forbidden
            | Why::Denied
            | Why::Protected
            | Why::Unreachable
            | Why::Unanswered
            | Why::Failed
    );
    Code::PushRefused {
        why,
        remote: redacted(&refused.remote),
        said: some(says_said, &refused.said),
        host: some(says_host, &refused.host),
        needs: None,
    }
}

/// A push with a connection's sign-in, refused: whose sign-in, for which repository, and what to do about it, in a line. A
/// sign-in the host didn't take is connected again; one it took but that may not write there is given write access, or swapped
/// for one that has it. Never git's own words, which stay under Details.
pub fn sign_in_refused(refused: &PushRefused, sign_in: &SignInRefused) -> String {
    let clean = |text: &Option<String>| text.as_deref().map(redacted).unwrap_or_default();
    let (host, said) = (clean(&refused.host), clean(&refused.said));
    let service = if host.is_empty() {
        "The code host"
    } else {
        &host
    };
    let SignInRefused {
        account,
        app,
        product,
        repository,
        cause,
    } = sign_in;
    let whose = if *app {
        format!("Althar’s {service} app, signed in as {account}")
    } else {
        format!("{account}’s token")
    };
    if refused.why == PushRefusal::Denied {
        return format!(
            "{service} didn’t take {whose} for a push to {repository}. Connect {service} again in Settings › Code hosts, then try again."
        );
    }
    // The account itself may not write there, as the host said when it was asked: a role, which no token of it changes.
    if *cause == Some(RefusedBy::Role) {
        return format!(
            "{service} won’t take a push to {repository} from {account}: the account may only read there. Ask its owners for write access, or connect {service} as an account that can push, then try again."
        );
    }
    let owner = repository.split('/').next().unwrap_or(repository);
    // What a token needs to push, where the host's tokens say it.
    let writes = (info_of(*product).hosting).and_then(|hosting| hosting.says.token_writes);
    let fix = match writes {
        _ if *app => format!("Give Althar’s app access to {repository} on {owner}"),
        Some(writes) => format!(
            "Give the token write access to {repository} ({}), or connect {service} with one that can push there",
            writes(owner)
        ),
        None => format!(
            "Give the token write access to {repository}, or connect {service} with one that can push there"
        ),
    };
    // The host said it is about writing: the sign-in reads there, and may not push.
    if *cause == Some(RefusedBy::Token) || WRITING.test(&said) {
        return format!(
            "{service} refused {whose} for {repository}: it can read the repository but not push to it. {fix}, then try again."
        );
    }
    // Only a refusal, with no word why: said as that, with the host's own line where it gave another.
    let words = match said.as_str() {
        "" => String::new(),
        _ => format!(" It said: {}", sentence(said)),
    };
    format!("{service} refused a push to {repository} with {whose}.{words} {fix}, then try again.")
}

/// The words of such a code; none for any other, or one that is said otherwise.
pub fn code_words(code: &Code) -> Option<String> {
    let errors = words().errors;
    let general = &errors.general;
    Some(match code {
        Code::ShipRefused { why } => {
            let table = &general.ship_refused;
            let said = match why {
                ShipRefusal::Held => table.held,
                ShipRefusal::Working => table.working,
                ShipRefusal::Nothing => table.nothing,
                ShipRefusal::NotShipping => table.not_shipping,
                ShipRefusal::Merging => table.merging,
                ShipRefusal::Unknown => return None,
            };
            said.to_owned()
        }
        Code::ChangeRefused {
            why: ChangeRefusedWhy::QueueHeld,
            ..
        } => errors.work.change_refused.queue_held(),
        Code::CantMerge {
            why,
            into,
            files,
            detail,
            change,
        } => {
            let table = &general.cant_merge;
            let files: Vec<&str> = files.iter().map(String::as_str).collect();
            let of = &Merge {
                into: into.as_deref(),
                files: &files,
                detail,
                change: change.as_deref(),
            };
            match why {
                MergeRefusal::PullRequest => table.pull_request(),
                MergeRefusal::Settled => table.settled(),
                MergeRefusal::Changed => table.changed(),
                MergeRefusal::Conflicts => table.conflicts(of),
                MergeRefusal::Resolving => table.resolving(of),
                MergeRefusal::Busy => table.busy(of),
                MergeRefusal::Submodule => table.submodule(of),
                MergeRefusal::Unreadable => table.unreadable(),
                MergeRefusal::Untracked => table.untracked(of),
                MergeRefusal::Moved => table.moved(of),
                MergeRefusal::Missing => table.missing()?,
                MergeRefusal::Nothing => table.nothing(of),
                MergeRefusal::Astray => table.astray(of),
                MergeRefusal::Unknown => return None,
            }
        }
        Code::NotInWorkspace { why, name, said } => {
            let table = &general.not_in_workspace;
            let said = trim(said.as_deref().unwrap_or_default());
            let said = match said {
                "" => String::new(),
                said if said.ends_with(['.', '!', '?']) => format!(" {said}"),
                said => format!(" {said}."),
            };
            match why {
                NotInWorkspaceWhy::Unsent => table.unsent(name),
                NotInWorkspaceWhy::Kept => table.kept(name),
                NotInWorkspaceWhy::Old => table.old(name),
                NotInWorkspaceWhy::SignIn => table.sign_in(name, &said),
                NotInWorkspaceWhy::Push => table.push(name, &said),
                NotInWorkspaceWhy::Unknown => return None,
            }
        }
        Code::NoChangeToOpen {
            why,
            files,
            paths,
            branch,
            on,
        } => {
            let table = &general.no_change_to_open;
            let files = match paths {
                Some(paths) => {
                    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
                    general.five_of(&paths)
                }
                None => files.clone().unwrap_or_default(),
            };
            match why {
                OpenRefusal::Working => table.working(),
                OpenRefusal::Settled => table.settled(),
                OpenRefusal::Opened => table.opened(),
                OpenRefusal::Nothing => table.nothing(),
                OpenRefusal::Uncommitted => table.uncommitted(&files),
                OpenRefusal::Conflicts => table.conflicts(&files),
                OpenRefusal::Elsewhere => {
                    let said = |word: &Option<String>| word.clone().unwrap_or_default();
                    table.elsewhere(&said(branch), &said(on))
                }
                OpenRefusal::Unknown => return None,
            }
        }
        Code::ScreenshotsRefused {
            why,
            caption,
            service,
            noun,
        } => {
            use ScreenshotsRefusedWhy as Why;
            let table = &errors.work.screenshots_refused;
            let text = |of: &Option<String>| of.clone().unwrap_or_default();
            match why {
                Why::Unkept => table.unkept(&text(caption)),
                Why::NoPictures => table.no_pictures(&text(service), &text(noun)),
                Why::AllLeftOut => table.all_left_out.to_owned(),
                Why::None => table.none.to_owned(),
                Why::Unknown => return None,
            }
        }
        Code::AttachRefused {
            why,
            name,
            state,
            branch,
            path,
            pushes,
            task,
            files,
            repositories,
            said,
        } => {
            use AttachRefusedWhy as Why;
            fn text(of: &Option<String>) -> &str {
                of.as_deref().unwrap_or_default()
            }
            let table = &errors.work.attach_refused;
            let listed = |of: &Option<Vec<String>>| of.clone().unwrap_or_default();
            let (files, has) = (listed(files), listed(repositories));
            let files: Vec<&str> = files.iter().map(String::as_str).collect();
            let has: Vec<&str> = has.iter().map(String::as_str).collect();
            let of = &Attach {
                name: text(name),
                state: text(state),
                branch: text(branch),
                path: text(path),
                pushes: text(pushes),
                task: text(task),
                files: &errors.general.five_of(&files),
                repositories: &has,
                said: text(said),
            };
            match why {
                Why::TaskClosed => table.task_closed(of),
                Why::LinkUnconnected => table.link_unconnected(),
                Why::NotAPullRequest => table.not_a_pull_request(),
                Why::OtherRepository => table.other_repository(of),
                Why::NoNumber => table.no_number(),
                Why::RepositoryUnconnected => table.repository_unconnected(),
                Why::Several => table.several(of),
                Why::NotThere => table.not_there(),
                Why::HostSaid => table.host_said(of),
                Why::Closed => table.closed(of),
                Why::Unplaced => table.unplaced(of),
                Why::ForkGone => table.fork_gone(of),
                Why::EditsDisabled => table.edits_disabled(of),
                Why::CantPush => table.cant_push(of),
                Why::Elsewhere => table.elsewhere(of),
                Why::Followed => table.followed(of),
                Why::SentTo => table.sent_to(of),
                Why::Unfetched => table.unfetched(of),
                Why::BranchTaken => table.branch_taken(of),
                Why::LeadWorking => table.lead_working(of),
                Why::Uncommitted => table.uncommitted(of),
                Why::Conflicts => table.conflicts(of),
                Why::Unknown => return None,
            }
        }
        Code::PushRefused {
            why,
            remote,
            said,
            host,
            needs,
        } => {
            let table = &errors.host.push_refused;
            let needs: Option<Vec<&str>> =
                (needs.as_ref()).map(|needs| needs.iter().map(|need| need.as_str()).collect());
            let host = host.as_deref().unwrap_or_default();
            let of = &Push {
                remote,
                host,
                r#where: if host.is_empty() { remote } else { host },
                said: said.as_deref().unwrap_or_default(),
                needs: needs.as_deref(),
            };
            match why {
                PushRefusal::Behind => table.behind(of),
                PushRefusal::Denied => table.denied(of),
                PushRefusal::Forbidden => table.forbidden(of),
                PushRefusal::Protected => table.protected(of),
                PushRefusal::Unreachable => table.unreachable(of),
                PushRefusal::Unanswered => table.unanswered(of),
                PushRefusal::Refused => table.refused(of),
                PushRefusal::Failed => table.failed(of),
                PushRefusal::Moved => table.moved(of),
                PushRefusal::Never => table.never(of),
                PushRefusal::ContributorForcePush => table.contributor_force_push(of),
                PushRefusal::MaintainerEditsDisabled => table.maintainer_edits_disabled(of),
                PushRefusal::ForkGone => table.fork_gone(of),
                PushRefusal::Unplaced => table.unplaced(of),
                PushRefusal::NoPushAddress => table.no_push_address(of),
                PushRefusal::SignInDenied => table.sign_in_denied()?,
                PushRefusal::SignInForbidden => table.sign_in_forbidden()?,
                PushRefusal::Queued => table.queued(of),
                PushRefusal::Unknown => return None,
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use althar_kit::errors::ErrorCode;
    use althar_rt_workflow::failed::{Failed, PushRefused, RefusedBy, SignInRefused};
    use althar_wire::server::Failure;
    use serde_json::{Value, json};

    use crate::errors::change_failed;

    fn failure(given: &Value) -> Failed {
        let text = |of: &Value, name: &str| of[name].as_str().map(str::to_owned);
        if given["_tag"] != "PushRefused" {
            // A code is its facts, named as the runtime's error names them but for these.
            let mut code = given.clone();
            if given["_tag"] == "NoChangeToOpen" {
                code["paths"] = given["files"].clone();
                code["files"] = given["detail"].clone();
            }
            code["detail"] = given["detail"].clone();
            let mut code = code.as_object().unwrap().clone();
            code.retain(|_, value| !value.is_null());
            if given["_tag"] == "CantMerge" && !code.contains_key("files") {
                code.insert("files".to_owned(), json!([]));
            }
            let code: ErrorCode = serde_json::from_value(Value::Object(code)).unwrap();
            return code.into();
        }
        let sign_in = given.get("signIn").map(|of| SignInRefused {
            account: text(of, "account").unwrap(),
            app: of["kind"] == "app",
            product: serde_json::from_value(of["product"].clone()).unwrap(),
            repository: text(of, "repository").unwrap(),
            cause: match of["cause"].as_str() {
                Some("role") => Some(RefusedBy::Role),
                Some(_) => Some(RefusedBy::Token),
                None => None,
            },
        });
        PushRefused {
            why: serde_json::from_value(given["why"].clone()).unwrap(),
            remote: text(given, "remote").unwrap(),
            said: text(given, "said"),
            host: text(given, "host"),
            detail: text(given, "detail").unwrap_or_default(),
            sign_in,
        }
        .into()
    }

    /// Every refusal of packages/runtime/tests/workflow/changes/changeWordVectors.test.ts said as the TypeScript says it.
    #[test]
    fn a_change_s_refusal_is_said_as_the_typescript_says_it() {
        let cases = include_str!("../tests/vectors/changeWords.json");
        let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
        assert!(cases.len() > 60);
        for case in &cases {
            let given = &case["input"];
            let Failure::Fail(said) = change_failed("Push")(failure(given)) else {
                panic!("a failure of the call's own")
            };
            let mut theirs = case["output"].clone();
            theirs["_tag"] = json!("ApiError");
            assert_eq!(serde_json::to_value(*said).unwrap(), theirs, "{given}");
        }
    }
}
