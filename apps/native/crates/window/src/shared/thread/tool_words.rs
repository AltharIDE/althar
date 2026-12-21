//! What a tool call says to the person, in plain words (the contracts' `words/toolWords.ts`, which `althar_contract` doesn't
//! hold). An agent names an MCP tool `mcp__<server>__<tool>` (Claude Code) or `mcp.<server>.<tool>` (Codex); that name is
//! for the agent, never for the screen. Althar's own tools read from a table ("Planning the task"); any other server's
//! tool, or one the table lacks, reads from its own name as words ("Searching issues").

use althar_words::words;

/// An MCP tool's server and tool, from the name an agent gives it; none for any other name.
pub fn mcp_name_of(name: &str) -> Option<(String, String)> {
    let trimmed = name.trim();
    let server_ok = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    let tool_ok = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
    };
    if let Some(rest) = trimmed.strip_prefix("mcp__") {
        // `indexOf('__', 1)`: the first `__` after the first character.
        let at = rest.get(1..)?.find("__")? + 1;
        let (server, tool) = (&rest[..at], &rest[at + 2..]);
        return (server_ok(server) && tool_ok(tool)).then(|| (server.to_owned(), tool.to_owned()));
    }
    if let Some(rest) = trimmed.strip_prefix("mcp.") {
        let (server, tool) = rest.split_once('.').unwrap_or((rest, ""));
        return (server_ok(server) && tool_ok(tool)).then(|| (server.to_owned(), tool.to_owned()));
    }
    None
}

/// A tool's own name as a phrase: `create_pull_request_review` is "Create pull request review".
fn phrase_of_name(tool: &str) -> String {
    let mut spaced = String::new();
    let mut before: Option<char> = None;
    for c in tool.chars() {
        if c.is_ascii_uppercase()
            && before.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        {
            spaced.push(' ');
        }
        spaced.push(c);
        before = Some(c);
    }
    let lowered = spaced.to_lowercase();
    let phrase: Vec<&str> = lowered
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|each| !each.is_empty())
        .collect();
    let phrase = phrase.join(" ");
    if phrase.is_empty() {
        return words().errors.tool.use_a_tool.to_owned();
    }
    let mut chars = phrase.chars();
    let first = chars
        .next()
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or_default();
    format!("{first}{}", chars.as_str())
}

/// Althar's own tool, from its table.
fn althar_phrase(tool: &str) -> Option<&'static str> {
    let table = &words().errors.tool.althar;
    Some(match tool {
        "accept_task" => table.accept_task,
        "add_issue" => table.add_issue,
        "add_part" => table.add_part,
        "add_review" => table.add_review,
        "answer_review_after_merge" => table.answer_review_after_merge,
        "answer_stuck_step" => table.answer_stuck_step,
        "approve_release_run" => table.approve_release_run,
        "attach_pull_request" => table.attach_pull_request,
        "cancel_errand" => table.cancel_errand,
        "canvas_archive" => table.canvas_archive,
        "canvas_get" => table.canvas_get,
        "canvas_list" => table.canvas_list,
        "canvas_look" => table.canvas_look,
        "canvas_open" => table.canvas_open,
        "canvas_publish" => table.canvas_publish,
        "canvas_read" => table.canvas_read,
        "canvas_resolve" => table.canvas_resolve,
        "change_automation" => table.change_automation,
        "change_issue" => table.change_issue,
        "change_issues" => table.change_issues,
        "change_lead" => table.change_lead,
        "change_part" => table.change_part,
        "change_settings" => table.change_settings,
        "close_pull_request" => table.close_pull_request,
        "comment_on_issue" => table.comment_on_issue,
        "compact_lead" => table.compact_lead,
        "create_branch" => table.create_branch,
        "draft_issue" => table.draft_issue,
        "draft_review" => table.draft_review,
        "draft_task" => table.draft_task,
        "drop_note" => table.drop_note,
        "edit_pull_request" => table.edit_pull_request,
        "fetch_from_remote" => table.fetch_from_remote,
        "find_issues" => table.find_issues,
        "find_pull_requests" => table.find_pull_requests,
        "find_base_again" => table.find_base_again,
        "find_tasks" => table.find_tasks,
        "finish_step" => table.finish_step,
        "hand_checks_to_person" => table.hand_checks_to_person,
        "hold_task" => table.hold_task,
        "install_dependencies" => table.install_dependencies,
        "join_changes" => table.join_changes,
        "keep_errand" => table.keep_errand,
        "keep_note" => table.keep_note,
        "keep_run" => table.keep_run,
        "leave_queue" => table.leave_queue,
        "link_pull_request" => table.link_pull_request,
        "list_automations" => table.list_automations,
        "list_models" => table.list_models,
        "list_notes" => table.list_notes,
        "list_presets" => table.list_presets,
        "list_tasks" => table.list_tasks,
        "mark_ready" => table.mark_ready,
        "merge_pull_request" => table.merge_pull_request,
        "message_lead" => table.message_lead,
        "move_to_front" => table.move_to_front,
        "offer_review" => table.offer_review,
        "open_pull_request" => table.open_pull_request,
        "open_task_pull_request" => table.open_task_pull_request,
        "page_click" => table.page_click,
        "page_dialog" => table.page_dialog,
        "page_evaluate" => table.page_evaluate,
        "page_hover" => table.page_hover,
        "page_logs" => table.page_logs,
        "page_move" => table.page_move,
        "page_open" => table.page_open,
        "page_press" => table.page_press,
        "page_screenshot" => table.page_screenshot,
        "page_scroll" => table.page_scroll,
        "page_select" => table.page_select,
        "page_snapshot" => table.page_snapshot,
        "page_state" => table.page_state,
        "page_type" => table.page_type,
        "page_viewport" => table.page_viewport,
        "page_wait" => table.page_wait,
        "pause_automation" => table.pause_automation,
        "pause_errand" => table.pause_errand,
        "project_overview" => table.project_overview,
        "propose_automation" => table.propose_automation,
        "propose_plan" => table.propose_plan,
        "publish_release" => table.publish_release,
        "push_accepted_task" => table.push_accepted_task,
        "push_tag" => table.push_tag,
        "push_task" => table.push_task,
        "push_task_branch" => table.push_task_branch,
        "push_to_pull_request" => table.push_to_pull_request,
        "read_check_log" => table.read_check_log,
        "read_checks" => table.read_checks,
        "read_default_branch_checks" => table.read_default_branch_checks,
        "read_errands" => table.read_errands,
        "read_issue" => table.read_issue,
        "read_pull_request" => table.read_pull_request,
        "read_release" => table.read_release,
        "read_release_steps" => table.read_release_steps,
        "read_settings" => table.read_settings,
        "read_task" => table.read_task,
        "read_task_diff" => table.read_task_diff,
        "read_thread" => table.read_thread,
        "read_turn" => table.read_turn,
        "record_setup" => table.record_setup,
        "remove_part" => table.remove_part,
        "rename_task" => table.rename_task,
        "reopen_pull_request" => table.reopen_pull_request,
        "reply_on_pull_request" => table.reply_on_pull_request,
        "rerun_check" => table.rerun_check,
        "rerun_failed_jobs" => table.rerun_failed_jobs,
        "resolve_conflicts" => table.resolve_conflicts,
        "restart_task" => table.restart_task,
        "resume_automation" => table.resume_automation,
        "resume_errand" => table.resume_errand,
        "review_after_merge" => table.review_after_merge,
        "review_pull_request" => table.review_pull_request,
        "run_automation_now" => table.run_automation_now,
        "run_it" => table.run_it,
        "run_project" => table.run_project,
        "screenshot" => table.screenshot,
        "set_goal" => table.set_goal,
        "set_part_of_issue" => table.set_part_of_issue,
        "set_run_command" => table.set_run_command,
        "settle_task" => table.settle_task,
        "ship_task" => table.ship_task,
        "show_pictures" => table.show_pictures,
        "skip_review" => table.skip_review,
        "start_anyway" => table.start_anyway,
        "start_change" => table.start_change,
        "start_helper" => table.start_helper,
        "start_task" => table.start_task,
        "stop_following" => table.stop_following,
        "stop_helper" => table.stop_helper,
        "stop_project" => table.stop_project,
        "stop_task" => table.stop_task,
        "try_again" => table.try_again,
        "update_branch" => table.update_branch,
        "wait_for_person" => table.wait_for_person,
        "wait_for" => table.wait_for,
        "wait_for_tasks" => table.wait_for_tasks,
        "work_toward" => table.work_toward,
        _ => return None,
    })
}

/// The phrase for a tool of a server: Althar's own from its table, any other from its name.
fn phrase_of(server: Option<&str>, tool: &str) -> String {
    server
        .is_none_or(|server| server.eq_ignore_ascii_case("althar"))
        .then(|| althar_phrase(tool))
        .flatten()
        .map_or_else(|| phrase_of_name(tool), str::to_owned)
}

/// How far along a tool call is, as its words say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolTense {
    Plain,
    Running,
    Done,
}

/// A phrase set in a tense, as the locale says one.
pub fn in_tense(phrase: &str, tense: ToolTense) -> String {
    match tense {
        ToolTense::Plain => phrase.to_owned(),
        ToolTense::Running => words().errors.tool.tensed(phrase, "running"),
        ToolTense::Done => words().errors.tool.tensed(phrase, "done"),
    }
}

/// The name of an MCP tool in plain words, or none where `name` is not an MCP tool's.
pub fn tool_words_of(name: &str, tense: ToolTense) -> Option<String> {
    if let Some((server, tool)) = mcp_name_of(name) {
        return Some(in_tense(&phrase_of(Some(&server), &tool), tense));
    }
    // Codex says Althar's own tools by the server, `althar.propose_plan`; OpenCode as `althar_propose_plan`.
    let trimmed = name.trim();
    let head = trimmed.get(..6)?;
    if !head.eq_ignore_ascii_case("althar") {
        return None;
    }
    let rest = &trimmed[6..];
    let own = rest
        .strip_prefix(['.', ':', '/'])
        .or_else(|| rest.strip_prefix('_'))?;
    (!own.is_empty()).then(|| in_tense(&phrase_of(Some("althar"), own), tense))
}

/// A title that is an MCP tool's raw name, said in plain words; any other title, as it is.
pub fn plain_title(title: &str) -> String {
    tool_words_of(title, ToolTense::Plain).unwrap_or_else(|| title.to_owned())
}

#[cfg(test)]
mod tests {
    //! `packages/contracts/tests/words/toolWords.test.ts`, ported where `toolWordsOf` and `plainTitle` are what the thread
    //! says a tool call by.
    use super::*;

    #[test]
    fn says_althars_own_tools_in_plain_words_in_the_tense_of_how_far_they_are() {
        let of = |name, tense| tool_words_of(name, tense).unwrap();
        assert_eq!(
            of("mcp__althar__propose_plan", ToolTense::Plain),
            "Plan the task"
        );
        assert_eq!(
            of("mcp__althar__propose_plan", ToolTense::Running),
            "Planning the task"
        );
        assert_eq!(
            of("mcp__althar__finish_step", ToolTense::Done),
            "Finished the step"
        );
        assert_eq!(
            of("mcp.althar.read_task", ToolTense::Running),
            "Reading the task"
        );
        assert_eq!(of("althar.list_tasks", ToolTense::Plain), "List the tasks");
        assert_eq!(
            of("althar_list_tasks", ToolTense::Running),
            "Listing the tasks"
        );
        assert_eq!(plain_title("althar_propose_plan"), "Plan the task");
        assert_eq!(
            of("mcp__althar__wait_for_tasks", ToolTense::Done),
            "Set what the task waits for"
        );
    }

    #[test]
    fn says_another_servers_tool_from_its_own_name() {
        let of = |name, tense| tool_words_of(name, tense).unwrap();
        assert_eq!(
            of("mcp__linear__list_issues", ToolTense::Running),
            "Listing issues"
        );
        assert_eq!(
            of("mcp__github__createPullRequest", ToolTense::Done),
            "Created pull request"
        );
        assert_eq!(of("mcp__x__weird_tool", ToolTense::Plain), "Weird tool");
    }

    #[test]
    fn says_a_tool_althars_table_lacks_as_words_never_its_raw_name() {
        assert_eq!(
            tool_words_of("mcp__althar__brand_new_thing", ToolTense::Plain).unwrap(),
            "Brand new thing"
        );
    }

    #[test]
    fn leaves_any_other_title_alone() {
        assert_eq!(tool_words_of("Read file.txt", ToolTense::Plain), None);
        assert_eq!(plain_title("npm test"), "npm test");
        assert_eq!(plain_title("mcp__althar__propose_plan"), "Plan the task");
    }
}
