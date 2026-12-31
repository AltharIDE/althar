//! What a task's lead has fetched from the code host, which only Althar signs in to (`fetch_from_remote`,
//! packages/runtime/src/connections/codeHosts/fetches.ts; ADR-011): into the person's repository, whose refs its worktree
//! shares. Althar's git never runs in the lead's.

use std::path::PathBuf;

use althar_kit::js;
use althar_rt_place::connections::fetches::{Fetched, Wanted};
use althar_rt_store::reads::rows;
use althar_rt_workers::runs::files::Ref;
use althar_rules::json::Json;
use althar_tools::failure::Failure;
use althar_tools::json::said;
use althar_tools::registry::{Answer, Call};

use super::planner::{Planner, Planning, text};

/// A repository of the task's, here.
struct Place {
    name: String,
    slug: String,
    repository: PathBuf,
    worktree: PathBuf,
}

fn refused<T>(words: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::Refused(words.into()))
}

fn names_of(places: &[Place]) -> String {
    let names: Vec<&str> = places.iter().map(|one| one.name.as_str()).collect();
    names.join(", ")
}

/// The one thing a call asks for.
fn wanted(given: &Json) -> Option<Wanted> {
    let asked = |name: &str| given.field(name).map(said);
    let branch = asked("branch").map(Wanted::Branch);
    let tag = asked("tag").map(Wanted::Tag);
    let pull_request = asked("pull_request").map(Wanted::PullRequest);
    let mut asked = [branch, tag, pull_request].into_iter().flatten();
    match (asked.next(), asked.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

/// What was fetched, and how to look at it, in words for the lead.
struct Told {
    fetched: String,
    switching: String,
}

fn told(got: &Fetched, subject: &str) -> Told {
    let short = js::slice_to(&got.commit, 12);
    let remote_branch = got.at.strip_prefix("refs/remotes/");
    let at = remote_branch
        .or_else(|| got.at.strip_prefix("refs/tags/"))
        .unwrap_or(&got.at);
    let what = match &got.pull_request {
        None => got.label.clone(),
        Some(pull) => match &pull.title {
            None => pull.name.clone(),
            Some(title) => format!("{} ({title})", pull.name),
        },
    };
    let subject = match subject {
        "" => String::new(),
        subject => format!(" ({subject})"),
    };
    let switching = match (&got.branch, remote_branch) {
        (Some(branch), Some(_)) => {
            format!("To work on it: `git switch -c {branch} {at} --no-track`.")
        }
        _ => format!("To look at it: `git switch --detach {short}`."),
    };
    Told {
        fetched: format!(
            "Fetched {what} from {}: {at} is at {short}{subject}",
            got.remote
        ),
        switching,
    }
}

impl Planner {
    /// The task's repositories here.
    async fn places_of(&self, task_id: &str) -> Result<Vec<Place>, Failure> {
        let (device_id, task_id) = (self.parts.instance.device_id.clone(), task_id.to_owned());
        let read = self.read(move |connection| {
            rows(
                connection,
                "SELECT b.display_name, b.slug, l.path, w.path FROM folders w
                JOIN repository_bindings b ON b.id = w.binding_id
                JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
                WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write'
                ORDER BY b.created_at, b.rowid",
                [&task_id, &device_id],
                |row| {
                    Ok(Place {
                        name: row.get(0)?,
                        slug: row.get(1)?,
                        repository: row.get::<_, String>(2)?.into(),
                        worktree: row.get::<_, String>(3)?.into(),
                    })
                },
            )
        });
        read.await
    }
}

/// `fetch_from_remote`.
pub(super) async fn fetch_from_remote(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let Some(task_id) = &call.access.task_id else {
        return refused("This tool is for a task’s lead.");
    };
    let given = call.input.unwrap_or_default();
    let Some(wanted) = wanted(&given) else {
        return refused("Give one of branch, tag or pull_request.");
    };
    let mut places = planner.places_of(task_id).await?;
    let all = names_of(&places);
    if places.is_empty() {
        return refused("Your task has no repository here to fetch into.");
    }
    if let Some(named) = text(&given, "repository") {
        let name = js::trim(named).to_lowercase();
        places.retain(|one| one.name.to_lowercase() == name || one.slug == name);
        if places.is_empty() {
            return refused(format!(
                "There's no repository called {named} in the task. Its repositories: {all}."
            ));
        }
    }
    let [place] = places.as_slice() else {
        return refused(format!("Say which repository, as repository: {all}."));
    };
    let got = planner.fetches.fetch(&place.repository, &wanted).await;
    let got = got.map_err(|why| Failure::Refused(why.0))?;
    let git = &planner.queries.git;
    let subject = ["log", "-1", "--format=%s", &got.commit];
    let subject = git.git(&place.repository, subject).await;
    let Told { fetched, switching } = told(&got, &subject.unwrap_or_default());
    // Working on a worker, its checkout there has it too, as the workspace has it now.
    let refs = [Ref {
        name: got.at.clone(),
        commit: got.commit.clone(),
    }];
    let work_back = &planner.work_back;
    match work_back.bring(task_id, &place.worktree, &refs).await {
        Err(why) => refused(format!(
            "{fetched} on the workspace, but couldn’t bring it to your checkout on the worker: {why} Don’t fetch it there yourself: it carries no sign-in."
        )),
        Ok(there) => {
            let there = if there {
                " in your checkout on the worker"
            } else {
                ""
            };
            Ok(Answer::Text(format!("{fetched}{there}. {switching}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use althar_rt_place::connections::fetches::Pull;

    use super::*;

    fn got(at: &str) -> Fetched {
        Fetched {
            commit: "0123456789abcdef".to_owned(),
            at: at.to_owned(),
            remote: "origin".to_owned(),
            branch: None,
            pull_request: None,
            label: "v1".to_owned(),
        }
    }

    fn told(got: &Fetched, subject: &str) -> String {
        let Told { fetched, switching } = super::told(got, subject);
        format!("{fetched}. {switching}")
    }

    #[test]
    fn says_what_it_got_and_how_to_look_at_it() {
        assert_eq!(
            told(&got("refs/tags/v1"), "Round it"),
            "Fetched v1 from origin: v1 is at 0123456789ab (Round it). To look at it: `git switch --detach 0123456789ab`."
        );
        let branch = Fetched {
            branch: Some("x/y".to_owned()),
            label: "x/y".to_owned(),
            ..got("refs/remotes/origin/x/y")
        };
        assert_eq!(
            told(&branch, ""),
            "Fetched x/y from origin: origin/x/y is at 0123456789ab. To work on it: `git switch -c x/y origin/x/y --no-track`."
        );
        let pull = Fetched {
            branch: Some("theirs".to_owned()),
            pull_request: Some(Pull {
                number: 12,
                name: "PR #12".to_owned(),
                title: Some("Round it".to_owned()),
            }),
            ..got("refs/althar/pull/12")
        };
        assert_eq!(
            told(&pull, ""),
            "Fetched PR #12 (Round it) from origin: refs/althar/pull/12 is at 0123456789ab. To look at it: `git switch --detach 0123456789ab`."
        );
    }

    #[test]
    fn asks_for_one_thing() {
        let of = |given: &str| wanted(&serde_json::from_str::<Json>(given).unwrap());
        assert_eq!(of("{}"), None);
        assert_eq!(of(r#"{"branch":"a","tag":"b"}"#), None);
        assert_eq!(
            of(r##"{"pull_request":12}"##),
            Some(Wanted::PullRequest("12".to_owned()))
        );
    }
}
