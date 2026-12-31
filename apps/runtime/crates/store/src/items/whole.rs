// Written by packages/runtime/scripts/rustCards.ts from the contract's cards. Don't edit it: run the script.
//! The cards Althar writes whole from a record, as the contract has them: which fields each has, in what order, and what
//! each holds.

use super::shape::{Field, Shape, kept, maybe, must};

const ISSUE_DRAFT_ISSUE_0: &[Field] = &[
    must("key", Shape::Text),
    must("url", Shape::Text),
];

const ISSUE_DRAFT_FIELDS_0: &[Field] = &[
    must("field", Shape::Words(&["status", "close", "priority", "assignee", "project", "milestone", "cycle", "parent", "estimate", "type", "components", "due", "title", "description", "comment", "link"])),
    must("to", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const ISSUE_DRAFT_FIELDS_1: &[Field] = &[
    must("field", Shape::Words(&["labels", "assignees"])),
    must("add", Shape::List(&Shape::Text)),
    must("remove", Shape::List(&Shape::Text)),
];

pub(super) const ISSUE_DRAFT: &[Field] = &[
    must("draftId", Shape::Text),
    must("product", Shape::Words(&["github", "gitlab", "bitbucket_cloud", "bitbucket_dc", "linear", "jira_cloud", "jira_dc", "trello", "clickup"])),
    must("tracker", Shape::Text),
    must("container", Shape::Text),
    must("title", Shape::Text),
    must("body", Shape::Text),
    must("labels", Shape::List(&Shape::Text)),
    must("priority", Shape::AnyOf(&[Shape::Words(&["urgent", "high", "medium", "low", "none"]), Shape::Null])),
    must("state", Shape::Words(&["pending", "waiting", "filing", "filed", "failed", "uncertain", "discarded"])),
    must("error", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("issue", Shape::AnyOf(&[Shape::Only(ISSUE_DRAFT_ISSUE_0), Shape::Null])),
    maybe("fields", Shape::List(&Shape::AnyOf(&[Shape::Only(ISSUE_DRAFT_FIELDS_0), Shape::Only(ISSUE_DRAFT_FIELDS_1)]))),
    maybe("direct", Shape::Flag),
    maybe("leftOff", Shape::List(&Shape::Text)),
    maybe("waitingUntil", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("revision", Shape::Number),
];

const PUSH_REQUEST_COMMITS: &[Field] = &[
    must("sha", Shape::Text),
    must("subject", Shape::Text),
];

pub(super) const PUSH_REQUEST: &[Field] = &[
    must("url", Shape::Text),
    must("where", Shape::Text),
    must("product", Shape::Words(&["github", "gitlab", "bitbucket_cloud", "bitbucket_dc", "linear", "jira_cloud", "jira_dc", "trello", "clickup"])),
    must("head", Shape::Text),
    must("commits", Shape::List(&Shape::Only(PUSH_REQUEST_COMMITS))),
    must("count", Shape::Number),
    must("moved", Shape::Flag),
    must("blocked", Shape::AnyOf(&[Shape::Words(&["rewritten", "behind", "unknown"]), Shape::Null])),
    must("state", Shape::Words(&["open", "pushed", "replaced", "closed"])),
    must("settledAt", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const REVIEW_DRAFT_COMMENTS: &[Field] = &[
    must("id", Shape::Text),
    must("path", Shape::Text),
    must("line", Shape::Number),
    must("body", Shape::Text),
    must("severity", Shape::Words(&["blocking", "major", "minor", "nit"])),
    must("kept", Shape::Flag),
];

const REVIEW_DRAFT_REVIEW_0: &[Field] = &[
    must("url", Shape::Text),
    must("at", Shape::Text),
];

const REVIEW_DRAFT_AUTOMATION_0: &[Field] = &[
    must("id", Shape::Text),
    must("name", Shape::Text),
    must("postsReviews", Shape::Flag),
];

const REVIEW_DRAFT_INSTRUCTIONS: &[Field] = &[
    must("repository", Shape::Text),
    must("path", Shape::Text),
    must("branch", Shape::Text),
    must("cut", Shape::Flag),
];

pub(super) const REVIEW_DRAFT: &[Field] = &[
    must("draftId", Shape::Text),
    must("product", Shape::Words(&["github", "gitlab", "bitbucket_cloud", "bitbucket_dc", "linear", "jira_cloud", "jira_dc", "trello", "clickup"])),
    must("repository", Shape::Text),
    must("number", Shape::Number),
    must("url", Shape::Text),
    must("title", Shape::Text),
    must("author", Shape::Text),
    must("outside", Shape::Flag),
    must("fork", Shape::Flag),
    must("drafter", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("account", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("suggested", Shape::Words(&["approve", "changes", "comment"])),
    must("verdict", Shape::AnyOf(&[Shape::Words(&["approve", "changes", "comment"]), Shape::Null])),
    must("summary", Shape::Text),
    must("comments", Shape::List(&Shape::Only(REVIEW_DRAFT_COMMENTS))),
    must("state", Shape::Words(&["pending", "posting", "posted", "failed", "uncertain", "discarded"])),
    must("error", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("review", Shape::AnyOf(&[Shape::Only(REVIEW_DRAFT_REVIEW_0), Shape::Null])),
    maybe("automation", Shape::AnyOf(&[Shape::Only(REVIEW_DRAFT_AUTOMATION_0), Shape::Null])),
    maybe("revision", Shape::Number),
    maybe("instructions", Shape::List(&Shape::Only(REVIEW_DRAFT_INSTRUCTIONS))),
];

const ISSUE_CHANGES_ISSUES: &[Field] = &[
    must("product", Shape::Words(&["github", "gitlab", "bitbucket_cloud", "bitbucket_dc", "linear", "jira_cloud", "jira_dc", "trello", "clickup"])),
    must("tracker", Shape::Text),
    must("key", Shape::Text),
    must("url", Shape::Text),
    must("title", Shape::Text),
    maybe("from", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("became", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("changes", Shape::List(&Shape::AnyOf(&[Shape::Only(ISSUE_DRAFT_FIELDS_0), Shape::Only(ISSUE_DRAFT_FIELDS_1)]))),
    must("applied", Shape::AnyOf(&[Shape::Flag, Shape::Null])),
    must("error", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

pub(super) const ISSUE_CHANGES: &[Field] = &[
    must("changesId", Shape::Text),
    must("note", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("noteUrl", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("task", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("state", Shape::Words(&["pending", "applying", "applied", "failed", "discarded"])),
    must("error", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("direct", Shape::Flag),
    must("issues", Shape::List(&Shape::Only(ISSUE_CHANGES_ISSUES))),
];

const AUTOMATION_DEFINITION_SCHEDULE_WEEK: &[Field] = &[
    must("every", Shape::Words(&["week"])),
    must("days", Shape::List(&Shape::Numbers(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]))),
    must("at", Shape::Text),
];

const AUTOMATION_DEFINITION_SCHEDULE_HOUR: &[Field] = &[
    must("every", Shape::Words(&["hour"])),
    must("minute", Shape::Number),
];

const AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY: &[Field] = &[
    must("field", Shape::Words(&["title", "author", "source", "target", "check", "comment", "commenter", "label"])),
    must("match", Shape::Words(&["contains", "excludes", "is", "isNot", "matches"])),
    must("value", Shape::Text),
];

const AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED: &[Field] = &[
    must("every", Shape::Words(&["pullRequestOpened"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_REVIEW_REQUESTED: &[Field] = &[
    must("every", Shape::Words(&["reviewRequested"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_PUSHED: &[Field] = &[
    must("every", Shape::Words(&["pullRequestPushed"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_CHECKS_FAILED: &[Field] = &[
    must("every", Shape::Words(&["checksFailed"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_CONFLICTED: &[Field] = &[
    must("every", Shape::Words(&["pullRequestConflicted"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_APPROVED: &[Field] = &[
    must("every", Shape::Words(&["pullRequestApproved"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_CHANGES_REQUESTED: &[Field] = &[
    must("every", Shape::Words(&["changesRequested"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_COMMENTED: &[Field] = &[
    must("every", Shape::Words(&["pullRequestCommented"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_MENTIONED: &[Field] = &[
    must("every", Shape::Words(&["mentioned"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_MERGED: &[Field] = &[
    must("every", Shape::Words(&["pullRequestMerged"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_CLOSED: &[Field] = &[
    must("every", Shape::Words(&["pullRequestClosed"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_BRANCH_PUSHED: &[Field] = &[
    must("every", Shape::Words(&["branchPushed"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_BRANCH_CHECKS_FAILED: &[Field] = &[
    must("every", Shape::Words(&["branchChecksFailed"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_ISSUE_OPENED: &[Field] = &[
    must("every", Shape::Words(&["issueOpened"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_ISSUE_ASSIGNED: &[Field] = &[
    must("every", Shape::Words(&["issueAssigned"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_SCHEDULE_ISSUE_LABELED: &[Field] = &[
    must("every", Shape::Words(&["issueLabeled"])),
    must("label", Shape::Text),
    maybe("match", Shape::Words(&["is", "contains", "matches"])),
    maybe("only", Shape::List(&Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED_ONLY))),
];

const AUTOMATION_DEFINITION_LEAD: &[Field] = &[
    must("agentId", Shape::Text),
    must("model", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("effort", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const AUTOMATION_DEFINITION_WORK_TASK: &[Field] = &[
    must("kind", Shape::Words(&["task"])),
    must("review", Shape::AnyOf(&[Shape::Only(AUTOMATION_DEFINITION_LEAD), Shape::Null])),
    must("end", Shape::AnyOf(&[Shape::Words(&["draft", "ready"]), Shape::Null])),
];

const AUTOMATION_DEFINITION_WORK_REVIEW: &[Field] = &[
    must("kind", Shape::Words(&["review"])),
    maybe("reviewRequested", Shape::Yes),
    maybe("newPushes", Shape::Yes),
];

const AUTOMATION_DEFINITION: &[Field] = &[
    must("name", Shape::Text),
    must("prompt", Shape::Text),
    must("schedule", Shape::AnyOf(&[Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_WEEK), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_HOUR), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_OPENED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_REVIEW_REQUESTED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_PUSHED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_CHECKS_FAILED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_CONFLICTED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_APPROVED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_CHANGES_REQUESTED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_COMMENTED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_MENTIONED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_MERGED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_PULL_REQUEST_CLOSED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_BRANCH_PUSHED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_BRANCH_CHECKS_FAILED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_ISSUE_OPENED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_ISSUE_ASSIGNED), Shape::Only(AUTOMATION_DEFINITION_SCHEDULE_ISSUE_LABELED)])),
    must("zone", Shape::Text),
    must("lead", Shape::Only(AUTOMATION_DEFINITION_LEAD)),
    must("work", Shape::AnyOf(&[Shape::Only(AUTOMATION_DEFINITION_WORK_TASK), Shape::Only(AUTOMATION_DEFINITION_WORK_REVIEW)])),
    must("allowEverything", Shape::Flag),
    must("minutes", Shape::Number),
    must("late", Shape::Words(&["once", "skip"])),
];

const AUTOMATION_ASK_0: &[Field] = &[
    must("what", Shape::Words(&["resume", "run"])),
    must("done", Shape::Flag),
];

pub(super) const AUTOMATION: &[Field] = &[
    must("automationId", Shape::Text),
    must("definition", Shape::Only(AUTOMATION_DEFINITION)),
    must("was", Shape::AnyOf(&[Shape::Only(AUTOMATION_DEFINITION), Shape::Null])),
    maybe("approved", Shape::Only(AUTOMATION_DEFINITION)),
    must("ask", Shape::AnyOf(&[Shape::Only(AUTOMATION_ASK_0), Shape::Null])),
    maybe("changed", Shape::Flag),
    must("state", Shape::Words(&["proposed", "on", "paused", "deleted"])),
    must("nextAt", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("revision", Shape::Number),
    kept("wasState", Shape::Text),
];

pub(super) const TASK_ASK: &[Field] = &[
    must("taskId", Shape::Text),
    must("threadId", Shape::Text),
    must("slug", Shape::Text),
    must("title", Shape::Text),
    must("move", Shape::Words(&["stop", "stop_turn", "hold", "restart", "done", "keep", "discard", "merge_here", "push_here", "as_is", "skip_review", "again", "hand_on"])),
    maybe("to", Shape::Text),
    must("why", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("state", Shape::Words(&["open", "done", "declined", "moot"])),
    must("said", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const SETTING_MOVES: &[Field] = &[
    must("key", Shape::Text),
    must("label", Shape::Text),
    must("before", Shape::Text),
    must("after", Shape::Text),
    maybe("changes", Shape::List(&Shape::Text)),
    maybe("widens", Shape::Flag),
];

const SETTING_BY: &[Field] = &[
    must("kind", Shape::Words(&["person", "coordinator", "lead"])),
    must("taskId", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("title", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

pub(super) const SETTING: &[Field] = &[
    must("changeId", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("section", Shape::Text),
    must("title", Shape::Text),
    must("project", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("moves", Shape::List(&Shape::Only(SETTING_MOVES))),
    must("by", Shape::Only(SETTING_BY)),
    must("loosens", Shape::Flag),
    must("words", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("why", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("state", Shape::Words(&["asked", "done", "undone", "declined", "moot"])),
    must("said", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const SMALL_CHANGE_STEPS: &[Field] = &[
    must("key", Shape::Words(&["started", "changed", "checks", "merged", "review"])),
    must("what", Shape::Text),
    must("at", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("done", Shape::Flag),
];

const SMALL_CHANGE_CHANGE_0_CHANGE: &[Field] = &[
    must("id", Shape::Text),
    must("name", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("below", Shape::Text),
    maybe("waitsFor", Shape::Text),
];

const SMALL_CHANGE_CHANGE_0_CHECKS_0_LIST: &[Field] = &[
    must("name", Shape::Text),
    must("state", Shape::Words(&["queued", "running", "passed", "failed", "skipped", "cancelled", "neutral"])),
    must("summary", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const SMALL_CHANGE_CHANGE_0_CHECKS_0: &[Field] = &[
    must("outcome", Shape::Words(&["none", "running", "passed", "failed"])),
    must("passed", Shape::Number),
    must("failed", Shape::Number),
    must("running", Shape::Number),
    must("total", Shape::Number),
    must("failing", Shape::List(&Shape::Text)),
    must("list", Shape::List(&Shape::Only(SMALL_CHANGE_CHANGE_0_CHECKS_0_LIST))),
];

const SMALL_CHANGE_CHANGE_0_PUSHING: &[Field] = &[
    must("held", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("ship", Shape::Flag),
];

const SMALL_CHANGE_CHANGE_0_DIVERGED_0: &[Field] = &[
    must("kind", Shape::Words(&["rewritten", "moved"])),
    must("local", Shape::Number),
    must("onPullRequest", Shape::AnyOf(&[Shape::Number, Shape::Null])),
];

const SMALL_CHANGE_CHANGE_0_SCREENSHOTS: &[Field] = &[
    must("standing", Shape::Words(&["unposted", "posted", "changed"])),
    must("changed", Shape::Number),
    must("synced", Shape::Flag),
    must("leftOut", Shape::List(&Shape::Text)),
    must("commentUrl", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("failed", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const SMALL_CHANGE_CHANGE_0_NEEDS_APART: &[Field] = &[
    must("passed", Shape::Number),
    must("failed", Shape::List(&Shape::Text)),
    must("running", Shape::Number),
];

const SMALL_CHANGE_CHANGE_0_NEEDS: &[Field] = &[
    must("kind", Shape::Words(&["checks", "approvals", "code_owners", "changes_requested", "conversations", "up_to_date", "conflicts", "draft", "pushed", "signatures", "linear_history", "merge_queue", "other"])),
    must("state", Shape::Words(&["met", "unmet", "waiting", "unknown"])),
    maybe("have", Shape::Number),
    maybe("need", Shape::Number),
    maybe("who", Shape::List(&Shape::Text)),
    maybe("said", Shape::Text),
    maybe("required", Shape::List(&Shape::Text)),
    maybe("apart", Shape::Only(SMALL_CHANGE_CHANGE_0_NEEDS_APART)),
];

const SMALL_CHANGE_CHANGE_0_CHECKS_WENT: &[Field] = &[
    must("pushes", Shape::Number),
    must("fixes", Shape::Number),
];

const SMALL_CHANGE_CHANGE_0_WHEN_GREEN: &[Field] = &[
    must("state", Shape::Words(&["waiting", "sent_back"])),
    maybe("head", Shape::Text),
    maybe("reason", Shape::Text),
    maybe("press", Shape::Text),
    maybe("errand", Shape::Text),
];

const SMALL_CHANGE_CHANGE_0: &[Field] = &[
    must("product", Shape::Words(&["github", "gitlab", "bitbucket_cloud", "bitbucket_dc", "linear", "jira_cloud", "jira_dc", "trello", "clickup"])),
    must("number", Shape::Number),
    must("title", Shape::Text),
    must("url", Shape::Text),
    must("state", Shape::Words(&["open", "merged", "closed"])),
    must("draft", Shape::Flag),
    must("noun", Shape::Text),
    must("short", Shape::Text),
    must("prefix", Shape::Text),
    must("repository", Shape::Text),
    must("slug", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("change", Shape::Only(SMALL_CHANGE_CHANGE_0_CHANGE)),
    must("additions", Shape::AnyOf(&[Shape::Number, Shape::Null])),
    must("deletions", Shape::AnyOf(&[Shape::Number, Shape::Null])),
    must("changedFiles", Shape::AnyOf(&[Shape::Number, Shape::Null])),
    must("checks", Shape::AnyOf(&[Shape::Only(SMALL_CHANGE_CHANGE_0_CHECKS_0), Shape::Null])),
    maybe("target", Shape::Text),
    maybe("conflicts", Shape::AnyOf(&[Shape::Flag, Shape::Null])),
    maybe("queued", Shape::Flag),
    must("head", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("listening", Shape::Flag),
    must("localHead", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    maybe("maintainerEdit", Shape::Flag),
    must("unpushed", Shape::Number),
    maybe("pushing", Shape::Only(SMALL_CHANGE_CHANGE_0_PUSHING)),
    must("diverged", Shape::AnyOf(&[Shape::Only(SMALL_CHANGE_CHANGE_0_DIVERGED_0), Shape::Null])),
    maybe("screenshots", Shape::Only(SMALL_CHANGE_CHANGE_0_SCREENSHOTS)),
    maybe("needs", Shape::List(&Shape::Only(SMALL_CHANGE_CHANGE_0_NEEDS))),
    maybe("canBypassQueue", Shape::Flag),
    maybe("checksWent", Shape::Only(SMALL_CHANGE_CHANGE_0_CHECKS_WENT)),
    maybe("whenGreen", Shape::Only(SMALL_CHANGE_CHANGE_0_WHEN_GREEN)),
];

const SMALL_CHANGE_REVIEW_0: &[Field] = &[
    must("taskId", Shape::Text),
    must("slug", Shape::Text),
    must("threadId", Shape::Text),
    must("title", Shape::Text),
];

const SMALL_CHANGE_REVIEW_BEFORE: &[Field] = &[
    must("state", Shape::Words(&["running", "clear", "found", "stopped"])),
    must("findings", Shape::Number),
    must("at", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const SMALL_CHANGE_AFTER_MERGE: &[Field] = &[
    must("project", Shape::Words(&["major", "all", "none"])),
    must("task", Shape::AnyOf(&[Shape::Words(&["review", "none"]), Shape::Null])),
    must("holds", Shape::Words(&["major", "all", "none"])),
];

const SMALL_CHANGE_REVIEWER_0: &[Field] = &[
    must("agentId", Shape::Text),
    must("model", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

const SMALL_CHANGE_REVIEW_AFTER: &[Field] = &[
    must("state", Shape::Words(&["running", "clear", "quiet", "found", "fixing", "left", "stopped"])),
    must("findings", Shape::Number),
    must("at", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("item", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

pub(super) const SMALL_CHANGE: &[Field] = &[
    must("taskId", Shape::Text),
    must("threadId", Shape::Text),
    must("slug", Shape::Text),
    must("title", Shape::Text),
    must("lead", Shape::Only(AUTOMATION_DEFINITION_LEAD)),
    must("skips", Shape::List(&Shape::Text)),
    maybe("reviewAfterMerge", Shape::Flag),
    must("steps", Shape::List(&Shape::Only(SMALL_CHANGE_STEPS))),
    must("change", Shape::AnyOf(&[Shape::Only(SMALL_CHANGE_CHANGE_0), Shape::Null])),
    maybe("review", Shape::AnyOf(&[Shape::Only(SMALL_CHANGE_REVIEW_0), Shape::Null])),
    maybe("fullTask", Shape::AnyOf(&[Shape::Only(SMALL_CHANGE_REVIEW_0), Shape::Null])),
    maybe("reviewBefore", Shape::Only(SMALL_CHANGE_REVIEW_BEFORE)),
    maybe("afterMerge", Shape::Only(SMALL_CHANGE_AFTER_MERGE)),
    maybe("reviewer", Shape::AnyOf(&[Shape::Only(SMALL_CHANGE_REVIEWER_0), Shape::Null])),
    maybe("reviewAfter", Shape::Only(SMALL_CHANGE_REVIEW_AFTER)),
];

const MODEL_MOVE_WHY: &[Field] = &[
    must("percent", Shape::Number),
    must("plan", Shape::Text),
    must("window", Shape::Text),
    must("resetsAt", Shape::AnyOf(&[Shape::Text, Shape::Null])),
];

pub(super) const MODEL_MOVE: &[Field] = &[
    must("taskId", Shape::Text),
    must("from", Shape::Only(SMALL_CHANGE_REVIEWER_0)),
    must("to", Shape::Only(SMALL_CHANGE_REVIEWER_0)),
    must("why", Shape::Only(MODEL_MOVE_WHY)),
    must("kept", Shape::Flag),
];

const MERGE_LINE_ROWS: &[Field] = &[
    must("number", Shape::Number),
    must("title", Shape::Text),
    must("url", Shape::Text),
    must("state", Shape::Words(&["waiting", "checks", "queued", "merging", "merged", "sent_back", "conflict"])),
    maybe("reason", Shape::Text),
];

pub(super) const MERGE_LINE: &[Field] = &[
    must("key", Shape::Text),
    must("branch", Shape::AnyOf(&[Shape::Text, Shape::Null])),
    must("rows", Shape::List(&Shape::Only(MERGE_LINE_ROWS))),
];
