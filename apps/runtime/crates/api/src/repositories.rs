//! Projects made, removed, and what they are made of, of the `projects` area (packages/runtime/src/api/projects.ts): a
//! folder opened as one, its repositories read, added and set, and its own words.

use std::path::Path;

use althar_domain::{ChangeTarget, RepositoryRole};
use althar_git::forks::By as SaidBy;
use althar_kit::errors::{ErrorCode, ProjectRefusal};
use althar_record::fields;
use althar_rt_place::connections::State;
use althar_rt_place::projects::By;
use althar_rt_place::projects::opening::{Open, OpenedProject};
use althar_rt_place::projects::repositories::{ProjectRepository, RepositoryFork};
use althar_rt_place::projects::setting::{SetRepository, SetupChange};
use althar_rt_place::projects::setup::Recorded;
use althar_rt_place::settings::NewProjectDefaults;
use althar_rt_place::worktrees::local::local_tasks_in;
use althar_rt_read::{home, links};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_wire::generated::{
    AddParentRemotePayload, AddRepositoriesPayload, ChangeTarget as WireTarget,
    ConnectionSummaryState, CreateBranchPayload, FindProjectsPayload, GetRepositoriesPayload,
    GetRepositoryScriptsPayload, GetVocabularyPayload, KeptSetup, KeptSetupBy,
    ListRepositoryFoldersPayload, OpenProjectPayload, Product, ProjectInk,
    ProjectRepository as RepositoryView, ProjectRepositoryFork, ProjectRepositoryForkBy,
    ProjectSummary, RemoveProjectPayload, RepositoryFolders, RepositoryHost, RepositoryHostAccount,
    RepositoryRole as WireRole, RepositoryScript, SetRepositoryPayload, UsageLimit,
};
use althar_wire::server::Answered;

use futures_util::future::{join_all, try_join_all};

use crate::commanded::Commanded;
use crate::commands::cause;
use crate::errors::{act_failed, connection_failed, read_failed};
use crate::{Asked, Services, read};

/// `FindProjects`.
pub async fn find_projects(asked: Asked<FindProjectsPayload>) -> Answered<Vec<String>> {
    read("FindProjects", asked, |connection, _, payload| {
        links::projects_named(connection, &payload.named)
    })
    .await
}

/// `OpenProject`.
pub async fn open_project(asked: Commanded<OpenProjectPayload>) -> Answered<ProjectSummary> {
    let services = asked.services.clone();
    let opened = open(&asked).await.map_err(act_failed("OpenProject"))?;
    let listed = services
        .queries
        .read_cards(Lane::Interactive, home::projects_listed)
        .await
        .map_err(read_failed("OpenProject"))?;
    let found = listed.into_iter().find(|one| one.id == opened.project_id);
    Ok(found.unwrap_or_else(|| just_opened(opened)))
}

async fn open(asked: &Commanded<OpenProjectPayload>) -> Result<OpenedProject, ActError> {
    let (services, given) = (&asked.services, &asked.payload);
    let grants = &services.folders.grants;
    let path = grants.path(&given.grant).await?;
    // Each repository the person kept is named by its root, inside a folder they chose: the window names no other path.
    let roots = match &given.repositories {
        None => None,
        Some(kept) => {
            let mut roots = Vec::with_capacity(kept.len());
            for one in kept {
                roots.push(grants.inside(&one.grant, Some(&one.path)).await?);
            }
            Some(roots)
        }
    };
    let project_id = given.project_id.as_ref().map(ToString::to_string);
    let payload = fields! { "path" => path.as_str(), "projectId" if project_id.clone() };
    let open = Open {
        envelope: asked.envelope("project.open", payload),
        path,
        name: given.name.clone(),
        repositories: roots,
        project_id,
        bring_back: given.bring_back == Some(true),
        ink: given.ink,
        computer: false,
    };
    let cause = cause(&asked.caller.identity, &asked.command_id);
    services.projects.open(&cause, open).await
}

/// A project as it stands where the list of them doesn't have it yet.
fn just_opened(opened: OpenedProject) -> ProjectSummary {
    ProjectSummary {
        id: opened.project_id,
        name: opened.name,
        slug: opened.slug,
        ink: ProjectInk::Clay,
        last_work_at: None,
        repository: Some(opened.repository),
        repositories: Vec::new(),
        worktrees: None,
        tasks: 0.0.into(),
        running: 0.0.into(),
        yours: 0.0.into(),
        working: 0.0.into(),
        usage_limit: UsageLimit::Move,
        rotate_accounts: NewProjectDefaults::default().rotate_accounts,
        only_accounts: None,
        coordinator_thread_id: None,
        extra: Default::default(),
    }
}

/// `RemoveProject`. Nothing it had goes, on the disk or in the store; what still runs of it is stopped.
pub async fn remove_project(asked: Commanded<RemoveProjectPayload>) -> Answered<()> {
    const CALL: &str = "RemoveProject";
    let services = asked.services.clone();
    let project_id = asked.payload.project_id.clone();
    let of = project_id.clone();
    let local = services
        .queries
        .read(Lane::Interactive, move |connection, reading| {
            local_tasks_in(connection, &reading.instance.device_id, &of)
        });
    // A checkout its tasks hold stays theirs until all of them has stopped, counted from before it is removed; then it goes
    // back.
    let local = local.await.map_err(read_failed(CALL))?;
    let course = services.checkouts.course();
    let stopping: Vec<_> = local.iter().map(|task| course.counted(task)).collect();
    let cause = cause(&asked.caller.identity, &asked.command_id);
    let removing = project_id.clone();
    let removed = services.ledger.write(Some(cause), move |writing| {
        let by = By {
            instance: asked.instance(),
            command_id: Some(&asked.command_id),
        };
        by.remove(writing, &removing)
    });
    let threads = removed.await.map_err(act_failed(CALL))?;
    let going = &services.going;
    going.project_removed(project_id.clone(), threads).await;
    // What its Local tasks' agents left running in their checkouts, as a server outside their group, stops as a settled
    // task's does.
    for task in &local {
        let settled = going.task_settled(project_id.clone(), task.clone(), true);
        settled.await;
    }
    drop(stopping);
    if !local.is_empty() {
        services.checkouts.moved();
    }
    Ok(())
}

fn role_of(role: RepositoryRole) -> WireRole {
    let mut all = WireRole::ALL.iter().copied();
    all.find(|one| one.as_str() == role.as_str())
        .unwrap_or(WireRole::Other)
}

fn target_of(target: ChangeTarget) -> WireTarget {
    match target {
        ChangeTarget::Upstream => WireTarget::Upstream,
        ChangeTarget::Fork => WireTarget::Fork,
        ChangeTarget::UpstreamBranch => WireTarget::UpstreamBranch,
    }
}

fn setup_shown(recorded: Recorded) -> KeptSetup {
    KeptSetup {
        copy: recorded.copy,
        commands: recorded.commands,
        teardown: Some(recorded.teardown.unwrap_or_default()),
        by: match recorded.task_id {
            None => KeptSetupBy::Person,
            Some(_) => KeptSetupBy::Agent,
        },
        extra: Default::default(),
    }
}

/// A fork, as its project's page says it: whether the person can push to the repository it was forked from, as that one's
/// host says, and an offer, once, to push its tasks' branches there, once they can.
async fn fork_shown(services: &Services, fork: RepositoryFork) -> ProjectRepositoryFork {
    let asked = services.connections.can_push_to(&fork.upstream_url, false);
    let can_push = asked.await;
    let offers = fork.target != ChangeTarget::UpstreamBranch && !fork.offered;
    ProjectRepositoryFork {
        fork: fork.fork,
        upstream: fork.upstream,
        remote: fork.upstream_remote,
        by: match fork.by {
            SaidBy::Host => ProjectRepositoryForkBy::Host,
            SaidBy::Names => ProjectRepositoryForkBy::Names,
        },
        target: target_of(fork.target),
        can_push,
        offer: can_push == Some(true) && offers,
        extra: Default::default(),
    }
}

/// Where a repository's work goes, from its remote, with the code host Althar knows there and who it is signed in as; a
/// host it doesn't know by its address alone.
async fn host_of(services: &Services, remote: &str) -> Result<Option<RepositoryHost>, ReadError> {
    let Some(place) = services.connections.place_of(remote).await? else {
        return Ok(None);
    };
    let code = place.code.as_ref();
    let hosted = code.is_none_or(|code| code.hosted);
    let mut all = Product::ALL.iter().copied();
    let product = code.and_then(|code| all.find(|one| one.as_str() == code.product.as_str()));
    let name = code.map_or(&place.host, |code| &code.name).clone();
    Ok(Some(RepositoryHost {
        product,
        name,
        instance: (!hosted).then_some(place.host),
        path: place.path.join("/"),
        url: place.url,
        account: place.connection.map(|one| RepositoryHostAccount {
            state: match one.state {
                State::Ready => ConnectionSummaryState::Ready,
                _ => ConnectionSummaryState::ReauthRequired,
            },
            login: one.login,
            extra: Default::default(),
        }),
        extra: Default::default(),
    }))
}

async fn shown(services: &Services, one: ProjectRepository) -> Result<RepositoryView, ReadError> {
    let host = match &one.remote {
        Some(remote) => host_of(services, remote).await?,
        None => None,
    };
    let fork = match one.fork {
        Some(fork) => Some(fork_shown(services, fork).await),
        None => None,
    };
    Ok(RepositoryView {
        id: one.id,
        name: one.name,
        path: one.path,
        folder: one.folder,
        branch: one.branch,
        role: role_of(one.role),
        fork,
        tasks: (one.tasks as f64).into(),
        setup: one.setup.map(setup_shown),
        default_branch: Some(one.default_branch),
        work_toward: one.work_toward,
        branches: Some(one.branches),
        host,
        extra: Default::default(),
    })
}

/// `GetRepositories`.
pub async fn get_repositories(
    (services, _, payload): Asked<GetRepositoriesPayload>,
) -> Answered<Vec<RepositoryView>> {
    let failed = || read_failed("GetRepositories");
    let read = || services.projects.repositories(&payload.project_id);
    let list = read().await.map_err(failed())?;
    // Each fork as its host says, asked first, all at once: where a host's answer is new, they are read again with it.
    let clones = list.iter().filter_map(|one| one.path.as_deref());
    let asking = clones.map(|clone| services.connections.ask_parent(Path::new(clone)));
    let asked = join_all(asking).await;
    let list = match asked.contains(&true) {
        true => read().await.map_err(failed())?,
        false => list,
    };
    let all = list.into_iter().map(|one| shown(&services, one));
    try_join_all(all).await.map_err(failed())
}

/// `AddRepositories`.
pub async fn add_repositories(asked: Commanded<AddRepositoriesPayload>) -> Answered<()> {
    let (services, given) = (&asked.services, &asked.payload);
    let cause = cause(&asked.caller.identity, &asked.command_id);
    let path = services.folders.grants.path(&given.grant).await;
    let path = path.map_err(read_failed("AddRepositories"))?;
    let project_id = &given.project_id;
    let added = services
        .projects
        .add_repositories(&cause, project_id, &path);
    added.await.map_err(act_failed("AddRepositories"))
}

/// `SetRepository`.
pub async fn set_repository(asked: Commanded<SetRepositoryPayload>) -> Answered<()> {
    set(&asked).await.map_err(act_failed("SetRepository"))
}

async fn set(asked: &Commanded<SetRepositoryPayload>) -> Result<(), ActError> {
    let (services, given) = (&asked.services, &asked.payload);
    let target = given.change_target;
    // Its branches go upstream only where its host says now that the person can push there.
    if target == Some(WireTarget::UpstreamBranch) {
        let list = services.projects.repositories(&given.project_id).await?;
        let mut all = list.into_iter();
        let one = all.find(|one| one.id == given.repository_id);
        if let Some(fork) = one.and_then(|one| one.fork) {
            let can = services.connections.can_push_to(&fork.upstream_url, true);
            if can.await != Some(true) {
                let why = ProjectRefusal::NoUpstreamAccess;
                return Err(ErrorCode::ProjectRefused { why }.into());
            }
        }
    }
    let setup = given.setup.clone().map(|setup| {
        setup.map(|setup| SetupChange {
            copy: setup.copy,
            commands: setup.commands,
            teardown: setup.teardown,
        })
    });
    let change = SetRepository {
        role: given
            .role
            .and_then(|role| RepositoryRole::from_word(role.as_str())),
        change_target: target.and_then(|target| ChangeTarget::from_word(target.as_str())),
        not_now: given.not_now == Some(true),
        setup,
        work_toward: given.work_toward.clone(),
    };
    let cause = cause(&asked.caller.identity, &asked.command_id);
    let said_by = Some(asked.command_id.as_str());
    let (project_id, repository_id) = (&given.project_id, &given.repository_id);
    let projects = &services.projects;
    let set = projects.set_repository(&cause, said_by, project_id, repository_id, change);
    set.await
}

/// `AddParentRemote`.
pub async fn add_parent_remote(asked: Commanded<AddParentRemotePayload>) -> Answered<()> {
    let given = &asked.payload;
    let cause = cause(&asked.caller.identity, &asked.command_id);
    let projects = &asked.services.projects;
    let added = projects.add_parent_remote(&cause, &given.project_id, &given.repository_id);
    added.await.map(drop).map_err(act_failed("AddParentRemote"))
}

/// `CreateBranch`: its name, as made.
pub async fn create_branch(asked: Commanded<CreateBranchPayload>) -> Answered<String> {
    let (services, given) = (&asked.services, &asked.payload);
    let (project, repository) = (&given.project_id, &given.repository_id);
    let made = services
        .projects
        .make_branch(&services.connections, project, repository, &given.branch)
        .await;
    let made = made.map_err(connection_failed("CreateBranch"))?;
    // On the host now: the coordinator's copies list it from its next turn (DEV-324).
    services.sessions.host_moved(project);
    Ok(made)
}

/// `GetVocabulary`.
pub async fn get_vocabulary(
    (services, _, payload): Asked<GetVocabularyPayload>,
) -> Answered<Vec<String>> {
    let words = services.projects.words(&payload.project_id).await;
    words.map_err(read_failed("GetVocabulary"))
}

/// `ListRepositoryFolders`.
pub async fn list_repository_folders(
    (services, _, given): Asked<ListRepositoryFoldersPayload>,
) -> Answered<RepositoryFolders> {
    let listed = services
        .projects
        .folders(&given.project_id, &given.repository_id);
    let listed = listed.await.map_err(read_failed("ListRepositoryFolders"))?;
    Ok(RepositoryFolders {
        folders: listed.folders,
        truncated: listed.truncated,
        extra: Default::default(),
    })
}

/// `GetRepositoryScripts`.
pub async fn get_repository_scripts(
    (services, _, given): Asked<GetRepositoryScriptsPayload>,
) -> Answered<Vec<RepositoryScript>> {
    let scripts = services.projects.scripts(&given.project_id).await;
    let scripts = scripts
        .map_err(read_failed("GetRepositoryScripts"))?
        .into_iter();
    let shown = scripts.map(|one| RepositoryScript {
        repository: one.repository,
        package: one.script.package,
        name: one.script.name,
        body: one.script.body,
        command: one.script.command,
        extra: Default::default(),
    });
    Ok(shown.collect())
}
