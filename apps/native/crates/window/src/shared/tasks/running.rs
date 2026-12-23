//! What runs behind a conversation, as the Running pill over its composer shows it (the renderer's
//! `shared/tasks/running.ts`): what an agent left running, and what Althar runs of the project itself.

use std::sync::LazyLock;

use althar_contract::{BackgroundCommand, Launch};
use althar_kit_composer::running::RunningProcess;
use althar_words::words;
use jiff::Timestamp;
use regex::Regex;

use crate::features::project::worker_placement::worker_name_of;
use crate::shared::words::{ago, running};

/// Marks a run's row among a lead's in the pill, so the two never share an id.
const RUN: &str = "run:";

/// An address of a run on one of the workspace's workers, which says nothing to a person (`workerPreviewTarget`).
fn on_worker(url: &str) -> bool {
    static PREVIEW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^althar-preview://proc_[a-f0-9]{32}\.proj_[a-f0-9]{32}(?:[/?#]|$)")
            .expect("a pattern")
    });
    PREVIEW.is_match(url)
}

/// Where one answers, as the pill says it: the address without its scheme or a bare trailing slash; a run on a worker says
/// where it answers there, `hermes-box:5173`.
pub fn address_of(url: &str, shown: Option<&str>) -> String {
    if on_worker(url) {
        return shown
            .unwrap_or(words().app.shared.running.preview)
            .to_owned();
    }
    let bare = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    bare.strip_suffix('/').unwrap_or(bare).to_owned()
}

/// The id of the Althar run a pill row stands for, or none for one its lead left running.
pub fn run_id_of(row: &str) -> Option<&str> {
    row.strip_prefix(RUN)
}

/// How long one has run, or when it ended by itself.
fn since(started: &str, ended: Option<&str>, now: Timestamp) -> String {
    match ended {
        None => running(started, &now.to_string()),
        Some(at) => ago(at, now),
    }
}

fn left_running(command: &BackgroundCommand, now: Timestamp) -> RunningProcess {
    let says_more = |said: &Option<String>| {
        said.clone()
            .filter(|said| *said != command.command)
            .map(Into::into)
    };
    let ended = command.ended.as_ref();
    RunningProcess {
        id: command.id.clone().into(),
        command: command.command.clone().into(),
        name: says_more(&command.name),
        label: says_more(&command.label),
        url: command
            .url
            .as_deref()
            .map(|url| address_of(url, None).into()),
        since: Some(
            since(
                &command.started_at,
                ended.map(|ended| ended.at.as_str()),
                now,
            )
            .into(),
        ),
        exited: ended.map(|ended| ended.code.map(|code| code.get())),
        ..RunningProcess::default()
    }
}

fn launched(launch: &Launch, places: bool, now: Timestamp) -> RunningProcess {
    let says_more = |said: &Option<String>| {
        said.clone()
            .filter(|said| *said != launch.command)
            .map(Into::into)
    };
    RunningProcess {
        id: format!("{RUN}{}", launch.id).into(),
        command: launch.command.clone().into(),
        name: says_more(&launch.name),
        label: says_more(&launch.label),
        place: places.then(|| launch.r#where.clone().into()),
        // A branch's run names it on the pill, alone or among others.
        branch: launch.branch.clone().map(Into::into),
        url: launch
            .url
            .as_deref()
            .map(|url| address_of(url, launch.shown.as_deref()).into()),
        on: launch
            .worker_id
            .as_deref()
            .map(|worker| worker_name_of(worker, None).into()),
        since: Some(since(&launch.started_at, None, now).into()),
        // A run's output is its card's.
        output: Some(false),
        ..RunningProcess::default()
    }
}

/// What tasks left running that keep a place, each with the task it is from, as the list under a waiting one shows them.
pub fn kept_of(
    left: &[crate::shared::cards::holders::Left],
    now: Timestamp,
) -> Vec<RunningProcess> {
    left.iter()
        .map(|one| RunningProcess {
            id: one.id.clone().into(),
            place: Some(one.r#where.clone().into()),
            ..left_running(&one.command, now)
        })
        .collect()
}

/// What the pill over a composer lists: what the lead left running, then the runs under way. They are separate processes
/// with no shared identity, so each keeps its own row and its own Stop, whatever address they say. With `places`, where
/// each run runs is said.
pub fn pill_of(
    left: &[BackgroundCommand],
    launches: &[Launch],
    now: Timestamp,
    places: bool,
) -> Vec<RunningProcess> {
    left.iter()
        .map(|command| left_running(command, now))
        .chain(
            launches
                .iter()
                .filter(|launch| launch.ended.is_none())
                .map(|launch| launched(launch, places, now)),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_said_without_its_scheme_and_a_worker_s_by_where_it_answers() {
        assert_eq!(address_of("http://localhost:5173/", None), "localhost:5173");
        assert_eq!(address_of("https://site.dev/docs/", None), "site.dev/docs");
        let hex = "0123456789abcdef0123456789abcdef";
        let worker = format!("althar-preview://proc_{hex}.proj_{hex}/");
        assert_eq!(
            address_of(&worker, Some("hermes-box:5173")),
            "hermes-box:5173"
        );
        assert_eq!(
            address_of(&worker, None),
            words().app.shared.running.preview
        );
    }

    #[test]
    fn a_lead_s_command_and_a_run_keep_their_own_rows_where_they_say_one_address() {
        let now: Timestamp = "2026-07-01T12:10:00Z".parse().unwrap();
        let left = BackgroundCommand {
            id: "one".into(),
            command: "bun dev".into(),
            name: Some("Site".into()),
            label: Some("bun dev".into()),
            started_at: "2026-07-01T12:00:00Z".into(),
            url: Some("http://localhost:5173".into()),
            ..BackgroundCommand::default()
        };
        let run = Launch {
            id: "two".into(),
            command: "bun dev".into(),
            started_at: "2026-07-01T12:00:00Z".into(),
            url: Some("http://localhost:5173".into()),
            r#where: "althar".into(),
            ..Launch::default()
        };
        let over = Launch {
            id: "three".into(),
            ended: Some(Default::default()),
            ..run.clone()
        };
        let rows = pill_of(&[left], &[run, over], now, false);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_ref()).collect();
        assert_eq!(ids, ["one", "run:two"]);
        assert_eq!(rows[0].name.as_deref(), Some("Site"));
        assert_eq!(rows[0].label, None);
        assert_eq!(rows[0].output, None);
        assert_eq!(rows[1].output, Some(false));
        assert_eq!(rows[1].place, None);
        assert_eq!(run_id_of("run:two"), Some("two"));
        assert_eq!(run_id_of("one"), None);
    }
}
