//! What a call to a code host's command line, `gh` or `glab`, does that can't be undone, and what an agent never does
//! there. Unknown operations run (ADR-097).

use crate::context::{Kept, RuleId};
use crate::js::{self, pattern::patterns};
use crate::shell::name_of;

patterns! {
    DRAFT_NO_MORE = new(r"(?:^|\s)--draft(?:=|\s+)false(?:\s|$)");
    METHOD = new(r"^(-X|--method)(=|$)");
    JOINED_METHOD = new(r"^-X[A-Z]+$");
    GIVES_FIELDS = new(r"^(-[fF]|--field|--raw-field|--input)(=|$)");
    PUBLISHES = new(r"\/(merge|merges|releases)(?:\/|\s|$)|mergePullRequest|createRelease|deleteRepository");
    SPEAKS = new(r"\/(comments|reviews)(?:\/|\s|$)|addComment|addPullRequestReview|createIssue");
    OPENS = new(r"\/(issues|pulls)(?:\s|$)");
    TAG_REF = new(r"\brefs\/tags\b");
    REF = new(r"\brefs\b");
    REFS = new(r"\/(git\/)?refs(?:\/|\s|$)");
    DELETES = new(r"(^|\/|\s)(repos|refs|branches)\/");
    APPROVES = new(r"(?:^|\s)--approve(?:=|\s|$)");
    MAKES_PUBLIC = new(r"(?:^|\s)--visibility(?:=|\s+)public(?:\s|$)");
    REVIEWS = new(r"\bpulls\/[^/\s]+\/reviews\b");
    SAYS_APPROVE = new(r"APPROVE|--approve");
    REVIEW_MUTATION = new(r"\b(addPullRequestReview|mergeRequestApprove|mergeRequestAccept)\b");
    SAYS_APPROVE_ANY_CASE = any_case(r"approve");
    MERGE_REQUEST_APPROVE = new(r"\bmerge_requests\/[^/\s]+\/approve\b");
    VOUCHES = new(r"\b(statuses|check-runs|check-suites|createCommitStatus|createCheckRun|commitStatusCreate)\b");
    PROTECTION = new(r"\bbranches\/[^/\s]+\/protection\b|BranchProtectionRule|\bprotected_(branches|tags|environments)\b");
    ACCESS = new(r"\bcollaborators\b|\bmembers\b|\bdeploy_(tokens|keys)\b|\baccess_tokens\b|\bvariables\b|\bactions\/(permissions|secrets)\b|\bdependabot\/secrets\b|\bcodespaces\/secrets\b|\bci\/variables\b");
    PUBLIC = new("\"visibility\"\\s*:\\s*\"public\"|visibility(?:=|\":\\s*\"?)public|--visibility(?:=|\\s+)public");
}

/// What an agent never does on the person's code host: approve its own work or widen what the host lets agents do.
const SELF_APPROVAL_REFUSED: &str = "An agent doesn't approve its own work or widen what the host lets agents do. The person does that.";

/// A call to `gh` or `glab`.
struct HostCall<'a> {
    words: &'a [String],
    command: &'a str,
    action: &'a str,
}

impl<'a> HostCall<'a> {
    /// The call a command makes; none for any other program, or one that only asks for help.
    fn of(words: &'a [String]) -> Option<Self> {
        if !["gh", "glab"].contains(&name_of(js::word(words, 0)))
            || words
                .iter()
                .any(|word| word == "--help" || word == "--version")
        {
            return None;
        }
        let args = js::rest(words, 1);
        let mut named = args
            .iter()
            .enumerate()
            .filter(|(at, word)| {
                let valued = at.checked_sub(1).is_some_and(|before| {
                    ["-R", "--repo", "--hostname", "-H"].contains(&js::word(args, before))
                });
                !word.starts_with('-') && !valued
            })
            .map(|(_, word)| word.as_str());
        Some(Self {
            words,
            command: named.next().unwrap_or_default(),
            action: named.next().unwrap_or_default(),
        })
    }

    /// The value of a flag of `api`, joined with `=` or as the next word.
    fn value(&self, flag: &str) -> Option<&str> {
        self.words
            .iter()
            .find_map(|word| word.strip_prefix(flag)?.strip_prefix('='))
            .or_else(|| {
                let at = self.words.iter().position(|word| word == flag)?;
                self.words.get(at + 1).map(String::as_str)
            })
    }

    /// The method an `api` call goes by; none for one that only reads.
    fn changing_method(&self) -> Option<String> {
        let explicit = if self.words.iter().any(|word| METHOD.test(word)) {
            self.value("--method").or_else(|| self.value("-X"))
        } else {
            let joined = self.words.iter().find(|word| JOINED_METHOD.test(word));
            joined.map(|word| js::from(word, 2))
        };
        let gives = self.words.iter().any(|word| GIVES_FIELDS.test(word));
        let method = explicit
            .unwrap_or(if gives { "POST" } else { "GET" })
            .to_uppercase();
        (method != "GET" && method != "HEAD").then_some(method)
    }
}

/// What of a call to a code host the rules keep for the person: what can't be undone.
pub(crate) fn host_kept(words: &[String]) -> Option<Kept> {
    let call = HostCall::of(words)?;
    let kept = |reason: &str, rule: RuleId| Some(Kept::new(reason, rule).lasting());
    let publish = |reason: &str| kept(reason, RuleId::Deploy);
    let speak = || kept("Speaking for the person always asks.", RuleId::Speak);
    match (call.command, call.action) {
        ("auth", "token") => {
            return kept("Exporting credentials always asks.", RuleId::Outside);
        }
        ("pr" | "mr", "merge") => return publish("Merging always asks."),
        ("release", "create" | "upload" | "delete") => {
            return publish("Publishing or deleting a release always asks.");
        }
        ("pr" | "mr" | "issue", "create" | "comment" | "review" | "note") => return speak(),
        ("issue", "delete") => return publish("Deleting work on the host always asks."),
        ("release", "edit") => {
            return DRAFT_NO_MORE
                .test(&words.join(" "))
                .then(|| publish("Publishing a release always asks."))
                .flatten();
        }
        ("repo", "delete") => return publish("Deleting a repository always asks."),
        ("api", _) => {}
        _ => return None,
    }
    let method = call.changing_method()?;
    let input = words.join(" ");
    if PUBLISHES.test(&input) {
        return publish("Publishing, merging or teardown always asks.");
    }
    if SPEAKS.test(&input) || (method == "POST" && OPENS.test(&input)) {
        return speak();
    }
    // A ref written through the API moves a branch or makes a tag: git's own guard never sees it.
    if TAG_REF.test(&input) {
        return publish("Publishing a tag always asks.");
    }
    if REF.test(&input) && REFS.test(&input) {
        return kept(
            "Moving a branch or tag on the host always asks.",
            RuleId::DeleteBranch,
        );
    }
    if method == "DELETE" && DELETES.test(&input) {
        return kept("Deleting remote work always asks.", RuleId::DeleteBranch);
    }
    None
}

/// Why a `gh`/`glab` call is refused rather than asked: it would approve the agent's own work or widen access (ADR-097).
pub(crate) fn host_refused_reason(words: &[String]) -> Option<&'static str> {
    let call = HostCall::of(words)?;
    let line = words.join(" ");
    let refused = match (call.command, call.action) {
        ("pr" | "mr", "review") => APPROVES.test(&line),
        // GitLab approves with a command of its own, and a merge request's approval is the same self-approval.
        ("mr", "approve") | ("secret" | "variable", "set") => true,
        ("repo", "edit") => MAKES_PUBLIC.test(&line),
        ("api", _) => {
            call.changing_method()?;
            // An approval, a commit status or a check run is the agent vouching for its own work, by REST, `glab`'s own path or GraphQL.
            (REVIEWS.test(&line) && SAYS_APPROVE.test(&line))
                || (REVIEW_MUTATION.test(&line) && SAYS_APPROVE_ANY_CASE.test(&line))
                || MERGE_REQUEST_APPROVE.test(&line)
                || VOUCHES.test(&line)
                // Protection, collaborators, secrets and a public visibility widen what the host lets agents do.
                || PROTECTION.test(&line)
                || ACCESS.test(&line)
                || PUBLIC.test(&line)
        }
        _ => false,
    };
    refused.then_some(SELF_APPROVAL_REFUSED)
}
