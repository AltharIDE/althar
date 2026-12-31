//! What is said where a task's plan can't be changed or placed as asked (`changeRefused`, `reviewRefused` and
//! `placementRefused`, packages/contracts/src/words/workWords.ts).

use althar_kit::errors::{
    ChangeRefusedWhy, ErrorCode as Code, PlacementRefusedWhy, ReviewRefusedWhy,
};
use althar_words::args::{Change, Review};
use althar_words::words;

/// The words of such a code; none for any other, or a why whose refusal comes with what makes it.
pub fn code_words(code: &Code) -> Option<String> {
    let work = words().errors.work;
    Some(match code {
        Code::ChangeRefused {
            why,
            name,
            repository,
            repositories,
            branch,
            ..
        } => {
            let table = work.change_refused;
            let has: Vec<&str> = repositories.iter().flatten().map(String::as_str).collect();
            let of = &Change {
                name: name.as_deref().unwrap_or_default(),
                repository: repository.as_deref().unwrap_or_default(),
                repositories: &has,
                branch: branch.as_deref().unwrap_or_default(),
            };
            match why {
                ChangeRefusedWhy::TaskGone => table.task_gone(),
                ChangeRefusedWhy::ReviewStays => table.review_stays(),
                ChangeRefusedWhy::ReviewFromPullRequest => table.review_from_pull_request(),
                ChangeRefusedWhy::NoReviewerModel => table.no_reviewer_model(of),
                ChangeRefusedWhy::Unnamed => table.unnamed(),
                ChangeRefusedWhy::NoWorktree => table.no_worktree(),
                ChangeRefusedWhy::NoRepository => table.no_repository(of),
                ChangeRefusedWhy::NameTaken => table.name_taken(of),
                ChangeRefusedWhy::NothingBelow => table.nothing_below(of),
                ChangeRefusedWhy::NothingWaited => table.nothing_waited(of),
                ChangeRefusedWhy::StacksAndWaits => table.stacks_and_waits(),
                ChangeRefusedWhy::BranchTaken => table.branch_taken(of),
                _ => return None,
            }
        }
        Code::ReviewRefused {
            why,
            name,
            state,
            path,
            repositories,
            said,
        } => {
            let table = work.review_refused;
            let text = |text: &Option<String>| text.as_deref().unwrap_or_default().to_owned();
            let [name, state, path, said] = [name, state, path, said].map(text);
            let has: Vec<&str> = repositories.iter().flatten().map(String::as_str).collect();
            let of = &Review {
                name: &name,
                state: &state,
                path: &path,
                repositories: &has,
                said: &said,
            };
            match why {
                ReviewRefusedWhy::LinkUnconnected => table.link_unconnected(),
                ReviewRefusedWhy::NotAPullRequest => table.not_a_pull_request(),
                ReviewRefusedWhy::OtherRepository => table.other_repository(of),
                ReviewRefusedWhy::NoNumber => table.no_number(),
                ReviewRefusedWhy::RepositoryUnconnected => table.repository_unconnected(),
                ReviewRefusedWhy::Several => table.several(of),
                ReviewRefusedWhy::NotThere => table.not_there(),
                ReviewRefusedWhy::HostSaid => table.host_said(of),
                ReviewRefusedWhy::Unsupported => table.unsupported(),
                ReviewRefusedWhy::Closed => table.closed(of),
                ReviewRefusedWhy::Unfetched => table.unfetched(of),
                ReviewRefusedWhy::HeadMoved => table.head_moved(of),
                ReviewRefusedWhy::NoAgent => table.no_agent(),
                ReviewRefusedWhy::Settled => table.settled(),
                ReviewRefusedWhy::NothingToRun => table.nothing_to_run(),
                ReviewRefusedWhy::CopyElsewhere => table.copy_elsewhere(),
                ReviewRefusedWhy::NothingRuns => table.nothing_runs(),
                _ => return None,
            }
        }
        Code::PlacementRefused {
            why,
            name,
            count,
            most,
            workspace,
            ..
        } => {
            let table = work.placement_refused;
            let worker = name.as_deref().unwrap_or(work.that_worker);
            let home = workspace.as_deref().unwrap_or(work.the_workspace);
            match why {
                PlacementRefusedWhy::Aside => table.aside.to_owned(),
                PlacementRefusedWhy::NoneFree => table.none_free.to_owned(),
                PlacementRefusedWhy::Started => table.started.to_owned(),
                PlacementRefusedWhy::OnWorker => table.on_worker(worker, home),
                PlacementRefusedWhy::Workspace => work.plan_unfit.workspace(home),
                PlacementRefusedWhy::Review => work.plan_unfit.review(home),
                PlacementRefusedWhy::Local => work.plan_unfit.local.to_owned(),
                PlacementRefusedWhy::Repositories => {
                    let (count, most) = (count.unwrap_or_default(), most.unwrap_or(1));
                    work.repositories(name.as_deref(), count as f64, most as f64)
                }
                PlacementRefusedWhy::Lead => work.worker_unfit.lead.to_owned(),
                PlacementRefusedWhy::Gone => work.worker_unfit.gone(worker),
                _ => return None,
            }
        }
        _ => return None,
    })
}
