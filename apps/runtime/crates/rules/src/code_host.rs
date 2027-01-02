//! What a call to a code host's command line, `gh` or `glab`, does that can't be undone, and what an agent never does
//! there. Unknown operations run (ADR-097).

use crate::context::{Kept, RuleId};
use crate::effort::Effort;
use crate::js::{self, pattern::patterns};
use crate::programs::subcommands_of;
use crate::shell::{is_redirect, name_of};

patterns! {
    DRAFT_NO_MORE = new(r"(?:^|\s)--draft(?:=|\s+)false(?:\s|$)");
    /// What gives a call to `api` a body, which makes it a POST where it names no method.
    GIVES_FIELDS = new(r"^-i*[fF]|^--(?:field|raw-field|input|form)(?:=|$)");
    /// What the shell could make other words of.
    WORKED_OUT = new(r"[$`*?[{]");
    SETS_HELP = new(r"^-(?:-help|[A-Za-z]*h)=");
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

/// The flags of `gh` and `glab` that take no value, so a `--help` after one is no value of it.
const FLAGS_ALONE: &str = "--approve --request-changes --squash --merge --rebase --auto --auto-merge --disable-auto --admin \
    --delete-branch --remove-source-branch --draft --prerelease --generate-notes --verify-tag --clobber --cleanup-tag --fill \
    --fill-first --fill-verbose --web --yes --paginate --slurp --silent --include";

/// Whether the word after a flag can't be its value.
fn stands_alone(flag: &str) -> bool {
    flag.contains('=')
        || FLAGS_ALONE
            .split_ascii_whitespace()
            .any(|each| each == flag)
}

/// Whether a call only shows its help, or its version: a `--help` or `--version` that is a flag of its own. Not where it
/// could be the value of the flag before it (`--body --help`) or where the output goes, stands after `--`, is turned off
/// again (`--help=false`), or where the shell could make any of those of a word (`$MORE`): then the call is read as made.
fn only_helps(words: &[String]) -> bool {
    let mut before = "";
    let shown = words.iter().position(|word| {
        let shows = (word == "--help" || word == "--version")
            && !is_redirect(before)
            && (!before.starts_with('-') || stands_alone(before));
        before = word;
        shows
    });
    shown.is_some_and(|at| !words.iter().take(at).any(|word| word == "--"))
        && !words
            .iter()
            .any(|word| WORKED_OUT.test(word) || SETS_HELP.test(word))
}

/// A method as a word of a call names it.
enum Method<'a> {
    /// In the word itself: `-XDELETE`, `--method=DELETE`.
    Joined(&'a str),
    /// As the next word: `-X`.
    Next,
}

fn method_of(word: &str) -> Option<Method<'_>> {
    if word == "--method" {
        return Some(Method::Next);
    }
    if let Some(method) = word.strip_prefix("--method=") {
        return Some(Method::Joined(method));
    }
    // `-i` takes no value, so it may stand before the `X` in one word.
    let method = word
        .strip_prefix('-')?
        .trim_start_matches('i')
        .strip_prefix('X')?;
    Some(if method.is_empty() {
        Method::Next
    } else {
        Method::Joined(method.strip_prefix('=').unwrap_or(method))
    })
}

/// The methods a call to `api` names, in upper case: every one, as the next word, after `=` or joined to `-X`, as any that
/// changes something counts, whichever comes last.
fn methods_in(words: &[String]) -> Vec<String> {
    words
        .iter()
        .enumerate()
        .filter_map(|(at, word)| {
            let method = match method_of(word)? {
                Method::Joined(method) => method,
                Method::Next => words.get(at + 1)?,
            };
            Some(method.to_uppercase())
        })
        .collect()
}

/// A call to `gh` or `glab`.
struct HostCall<'a> {
    /// Its command and that one's action, by every reading of its words.
    runs: Vec<(&'a str, &'a str)>,
    /// Its words as one line.
    line: String,
    /// The methods a call to its API goes by that change something; none for one that only reads, or for any other call.
    methods: Vec<String>,
}

impl<'a> HostCall<'a> {
    /// The call a command makes; none for any other program, or one that only asks for help.
    fn of(words: &'a [String], effort: &Effort) -> Option<Self> {
        if !["gh", "glab"].contains(&name_of(js::word(words, 0))) || only_helps(words) {
            return None;
        }
        let runs = subcommands_of(words, effort);
        let mut methods = Vec::new();
        if runs.iter().any(|(command, _)| *command == "api") {
            methods = methods_in(words);
            if methods.is_empty() && words.iter().any(|word| GIVES_FIELDS.test(word)) {
                methods.push("POST".to_owned());
            }
            methods.retain(|method| method != "GET" && method != "HEAD");
        }
        Some(Self {
            runs,
            line: words.join(" "),
            methods,
        })
    }

    /// Whether it is one of these commands' actions, by any reading of its words.
    fn is(&self, commands: &[&str], actions: &[&str]) -> bool {
        self.runs
            .iter()
            .any(|(command, action)| commands.contains(command) && actions.contains(action))
    }

    /// Whether it goes by a method, among others.
    fn goes_by(&self, method: &str) -> bool {
        self.methods.iter().any(|each| each == method)
    }
}

/// What of a call to a code host the rules keep for the person: what can't be undone.
pub(crate) fn host_kept(words: &[String], effort: &Effort) -> Option<Kept> {
    let call = HostCall::of(words, effort)?;
    let line = &call.line;
    let kept = |reason: &str, rule: RuleId| Some(Kept::new(reason, rule).lasting());
    let publish = |reason: &str| kept(reason, RuleId::Deploy);
    let speak = || kept("Speaking for the person always asks.", RuleId::Speak);
    if call.is(&["auth"], &["token"]) {
        return kept("Exporting credentials always asks.", RuleId::Outside);
    }
    if call.is(&["pr", "mr"], &["merge"]) {
        return publish("Merging always asks.");
    }
    if call.is(&["release"], &["create", "upload", "delete"]) {
        return publish("Publishing or deleting a release always asks.");
    }
    if call.is(
        &["pr", "mr", "issue"],
        &["create", "comment", "review", "note"],
    ) {
        return speak();
    }
    if call.is(&["issue"], &["delete"]) {
        return publish("Deleting work on the host always asks.");
    }
    if call.is(&["release"], &["edit"]) && DRAFT_NO_MORE.test(line) {
        return publish("Publishing a release always asks.");
    }
    if call.is(&["repo"], &["delete"]) {
        return publish("Deleting a repository always asks.");
    }
    if call.methods.is_empty() {
        return None;
    }
    if PUBLISHES.test(line) {
        return publish("Publishing, merging or teardown always asks.");
    }
    if SPEAKS.test(line) || (call.goes_by("POST") && OPENS.test(line)) {
        return speak();
    }
    // A ref written through the API moves a branch or makes a tag: git's own guard never sees it.
    if TAG_REF.test(line) {
        return publish("Publishing a tag always asks.");
    }
    if REF.test(line) && REFS.test(line) {
        return kept(
            "Moving a branch or tag on the host always asks.",
            RuleId::DeleteBranch,
        );
    }
    if call.goes_by("DELETE") && DELETES.test(line) {
        return kept("Deleting remote work always asks.", RuleId::DeleteBranch);
    }
    None
}

/// Whether a call that changes something through `api` approves the agent's own work or widens access, as its line says.
fn vouches_or_widens(line: &str) -> bool {
    // An approval, a commit status or a check run is the agent vouching for its own work, by REST, `glab`'s own path or GraphQL.
    (REVIEWS.test(line) && SAYS_APPROVE.test(line))
        || (REVIEW_MUTATION.test(line) && SAYS_APPROVE_ANY_CASE.test(line))
        || MERGE_REQUEST_APPROVE.test(line)
        || VOUCHES.test(line)
        // Protection, collaborators, secrets and a public visibility widen what the host lets agents do.
        || PROTECTION.test(line)
        || ACCESS.test(line)
        || PUBLIC.test(line)
}

/// Why a `gh`/`glab` call is refused rather than asked: it would approve the agent's own work or widen access (ADR-097).
pub(crate) fn host_refused_reason(words: &[String], effort: &Effort) -> Option<&'static str> {
    let call = HostCall::of(words, effort)?;
    let line = &call.line;
    let refused = (call.is(&["pr", "mr"], &["review"]) && APPROVES.test(line))
        // GitLab approves with a command of its own, and a merge request's approval is the same self-approval.
        || call.is(&["mr"], &["approve"])
        || call.is(&["secret", "variable"], &["set"])
        || (call.is(&["repo"], &["edit"]) && MAKES_PUBLIC.test(line))
        || (!call.methods.is_empty() && vouches_or_widens(line));
    refused.then_some(SELF_APPROVAL_REFUSED)
}
