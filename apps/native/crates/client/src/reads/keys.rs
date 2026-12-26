//! The reads the window makes, each by its key (the renderer's `keys` and `reads(client)`, `data/reads.ts`): one
//! function a read, named as the renderer's key is, giving the [`Read`] a screen watches and the feed reads again.
//!
//! A key's name is the renderer's, so the feed's rules (which reads a change touches) read the same here.

use althar_contract::{
    AcpCatalog, AgentTools, AppSettings, ConnectionList, CoordinatorSnapshot,
    GetAgentCatalogPayload, GetAgentToolsPayload, GetCoordinatorPayload, GetInstructionsPayload,
    GetServerDetailPayload, GetThreadPayload, HomeSnapshot, Instructions,
    ListRepositoryOwnersPayload, NoPayload, ProjectList, RepositoryOwner, ServerDetail, SkillList,
    ThreadSnapshot, calls,
};

use std::cell::RefCell;
use std::rc::Rc;

use super::cache::{Read, ReadKey};

/// The projects, as they are listed (`['projects']`).
pub fn projects() -> Read<ProjectList> {
    Read::call::<calls::ListProjects>(ReadKey::new("projects"), ()).compared_by(lists_the_same)
}

/// Whether two answers list the same projects, wherever in the feed each was read.
fn lists_the_same(one: &ProjectList, other: &ProjectList) -> bool {
    // Taken apart, so that what the contract adds is compared too, or passed over by name.
    let ProjectList {
        cursor: _,
        positions: _,
        projects,
        extra,
    } = one;
    *projects == other.projects && *extra == other.extra
}

/// Where the home reads what the loop did from, for a window (`homeSince`): while the home is open, from where its
/// first read started, so nothing goes while the person looks; none once they leave, when it is read from then.
/// Clones are the same.
#[derive(Clone, Default)]
pub struct HomeSince(Rc<RefCell<Option<String>>>);

impl HomeSince {
    pub fn get(&self) -> Option<String> {
        self.0.borrow().clone()
    }

    /// From `since`, where it reads from nowhere yet.
    pub fn or(&self, since: &str) {
        self.0.borrow_mut().get_or_insert_with(|| since.to_owned());
    }

    pub fn clear(&self) {
        *self.0.borrow_mut() = None;
    }
}

/// The home (`['home']`): every project, and what the loop did since the person last left, from where `since` says.
pub fn home(since: &HomeSince) -> Read<HomeSnapshot> {
    let since = since.clone();
    Read::new(ReadKey::new("home"), move |calls, lane| {
        calls.call_in::<calls::GetHome>(
            althar_contract::GetHomePayload {
                since: since.get(),
                cached: Some(true),
                ..Default::default()
            },
            lane,
        )
    })
    .compared_by(tells_the_same)
}

/// Whether two answers show the same home, wherever in the feed each was read.
fn tells_the_same(one: &HomeSnapshot, other: &HomeSnapshot) -> bool {
    let HomeSnapshot {
        calls,
        cursor: _,
        events,
        looked,
        positions: _,
        projects,
        since,
        tasks,
        extra,
    } = one;
    *calls == other.calls
        && *events == other.events
        && *looked == other.looked
        && *projects == other.projects
        && *since == other.since
        && *tasks == other.tasks
        && *extra == other.extra
}

/// Althar's settings, as Settings shows them.
pub fn settings() -> Read<AppSettings> {
    Read::call::<calls::GetSettings>(ReadKey::new("settings"), NoPayload)
}

/// The person's MCP servers and skills, for every project: read again after each change from Settings.
/// The agents the person can connect, and the commands they saved (`GetAgentCatalog`).
pub fn agent_catalog() -> Read<AcpCatalog> {
    Read::call::<calls::GetAgentCatalog>(
        ReadKey::new("agentCatalog"),
        GetAgentCatalogPayload::default(),
    )
}

pub fn agent_tools() -> Read<AgentTools> {
    Read::call::<calls::GetAgentTools>(
        ReadKey::new("agentTools").of(None::<String>),
        GetAgentToolsPayload::default(),
    )
}

/// A server opened out: each agent's file as it keeps it, and its tools counted. Counting them starts the server: read as
/// it opens, and again only once it is opened again.
pub fn server_detail(name: &str, repository: Option<&str>) -> Read<ServerDetail> {
    Read::call::<calls::GetServerDetail>(
        ReadKey::new("agentTools")
            .of(Some("server".to_owned()))
            .of(Some(name.to_owned()))
            .of(repository.map(str::to_owned)),
        GetServerDetailPayload {
            name: name.to_owned(),
            repository: repository.map(str::to_owned),
            ..Default::default()
        },
    )
    .stale_after(Some(60_000))
    .kept_for(Some(60_000))
}

/// The skills in Althar's own store, whether each is up to date looked for apart.
pub fn skills() -> Read<SkillList> {
    Read::call::<calls::ListSkills>(ReadKey::new("skills"), NoPayload)
}

/// The person's instructions: every project's, then the project's where one is named.
pub fn instructions(project_id: Option<&str>) -> Read<Vec<Instructions>> {
    Read::call::<calls::GetInstructions>(
        ReadKey::new("instructions").of(project_id.map(str::to_owned)),
        GetInstructionsPayload {
            project_id: project_id.map(str::to_owned),
            ..Default::default()
        },
    )
}

/// A task's thread, its head without its items (`['thread', threadId]`): the store holds its items.
pub fn thread(thread_id: &str) -> Read<ThreadSnapshot> {
    Read::call::<calls::GetThread>(
        ReadKey::new("thread").of(thread_id.to_owned()),
        GetThreadPayload {
            thread_id: thread_id.to_owned(),
            limit: Some(0),
            ..Default::default()
        },
    )
}

/// A project's coordinator, its head without its items (`['coordinator', projectId]`).
pub fn coordinator(project_id: &str) -> Read<CoordinatorSnapshot> {
    Read::call::<calls::GetCoordinator>(
        ReadKey::new("coordinator").of(project_id.to_owned()),
        GetCoordinatorPayload {
            project_id: project_id.to_owned(),
            limit: Some(0),
            ..Default::default()
        },
    )
}

/// How many of a cut view's items are read at once, as a thread's pages are.
const VIEW_PAGE: i64 = 100;

/// The newest page of the coordinator's view as it was cleared (`version`), with what is still open carried in: the store
/// holds the thread's items, and not which of those from before the clear still show.
pub fn coordinator_view(project_id: &str, version: i64) -> Read<CoordinatorSnapshot> {
    Read::call::<calls::GetCoordinator>(
        ReadKey::new("coordinator-view")
            .of(project_id.to_owned())
            .of(version.to_string()),
        GetCoordinatorPayload {
            project_id: project_id.to_owned(),
            limit: Some(VIEW_PAGE),
            ..Default::default()
        },
    )
}

/// A project's canvases, its artifacts' among them (`['canvases', projectId]`).
pub fn canvases(project_id: &str) -> Read<Vec<althar_contract::CanvasSummary>> {
    Read::call::<calls::ListCanvases>(
        ReadKey::new("canvases").of(project_id.to_owned()),
        althar_contract::ListCanvasesPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// The owners a new repository on a code host may be put under (`['repository-owners', connectionId]`), kept five minutes.
pub fn repository_owners(connection_id: &str) -> Read<Vec<RepositoryOwner>> {
    Read::call::<calls::ListRepositoryOwners>(
        ReadKey::new("repository-owners").of(connection_id.to_owned()),
        ListRepositoryOwnersPayload {
            connection_id: connection_id.to_owned(),
            ..Default::default()
        },
    )
    .stale_after(Some(5 * 60_000))
}

/// Every preset, as Settings lists them (`['presets']`).
pub fn every_preset() -> Read<Vec<althar_contract::Preset>> {
    Read::call::<calls::ListPresets>(ReadKey::new("presets"), Default::default())
}

/// The presets a plan can start from, a project's own with them (`['presets', projectId]`).
pub fn presets(project_id: &str) -> Read<Vec<althar_contract::Preset>> {
    Read::call::<calls::ListPresets>(
        ReadKey::new("presets").of(project_id.to_owned()),
        althar_contract::ListPresetsPayload {
            project_id: Some(project_id.to_owned()),
            ..Default::default()
        },
    )
}

/// A project's workers as the workspace lists them now (`['project-workers', projectId]`): each view that shows them reads
/// them again, as how they stand moves without the workspace saying so.
pub fn project_workers(project_id: &str) -> Read<Vec<althar_contract::ProjectWorker>> {
    Read::call::<calls::ListProjectWorkers>(
        ReadKey::new("project-workers").of(project_id.to_owned()),
        althar_contract::ListProjectWorkersPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
    .stale_after(Some(0))
}

/// Where issues can be filed on a tracker connected, its teams (`['containers', connectionId]`): asked of the tracker
/// itself, so kept a while, as its teams change slowly.
pub fn containers(connection_id: &str) -> Read<Vec<althar_contract::TrackerContainer>> {
    Read::call::<calls::ListContainers>(
        ReadKey::new("containers").of(connection_id.to_owned()),
        althar_contract::ListContainersPayload {
            connection_id: connection_id.to_owned(),
            ..Default::default()
        },
    )
    .stale_after(Some(60_000))
}

/// A project's rules (`['rules', projectId]`).
pub fn rules(project_id: &str) -> Read<althar_contract::ProjectRulesView> {
    Read::call::<calls::GetProjectRules>(
        ReadKey::new("rules").of(project_id.to_owned()),
        althar_contract::GetProjectRulesPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// A project's notes, as its coordinator keeps them (`['notes', projectId]`).
pub fn notes(project_id: &str) -> Read<Vec<althar_contract::ProjectNote>> {
    Read::call::<calls::GetProjectNotes>(
        ReadKey::new("notes").of(project_id.to_owned()),
        althar_contract::GetProjectNotesPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// A project's merged work by day, for the head of its settings (`['pulse', projectId]`).
pub fn pulse(project_id: &str) -> Read<althar_contract::ProjectPulse> {
    Read::call::<calls::GetProjectPulse>(
        ReadKey::new("pulse").of(project_id.to_owned()),
        althar_contract::GetProjectPulsePayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// The tracker a project is bound to (`['projectTracker', projectId]`).
pub fn project_tracker(project_id: &str) -> Read<Option<althar_contract::ProjectTracker>> {
    Read::call::<calls::GetProjectTracker>(
        ReadKey::new("projectTracker").of(project_id.to_owned()),
        althar_contract::GetProjectTrackerPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// A project's automations (`['automations', projectId]`).
pub fn automations(project_id: &str) -> Read<althar_contract::AutomationsSnapshot> {
    Read::call::<calls::GetAutomations>(
        ReadKey::new("automations").of(project_id.to_owned()),
        althar_contract::GetAutomationsPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// One automation, as its own page has it (`['automation', automationId]`).
pub fn automation(automation_id: &str) -> Read<althar_contract::AutomationSnapshot> {
    Read::call::<calls::GetAutomation>(
        ReadKey::new("automation").of(automation_id.to_owned()),
        althar_contract::GetAutomationPayload {
            automation_id: automation_id.to_owned(),
            ..Default::default()
        },
    )
}

/// Where a project's artifacts go in git (`['artifactsPlace', projectId]`).
pub fn artifacts_place(project_id: &str) -> Read<althar_contract::ArtifactsPlace> {
    Read::call::<calls::GetArtifactsPlace>(
        ReadKey::new("artifactsPlace").of(project_id.to_owned()),
        althar_contract::GetArtifactsPlacePayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// A repository's folders (`['repositoryFolders', projectId, repositoryId]`).
pub fn repository_folders(
    project_id: &str,
    repository_id: &str,
) -> Read<althar_contract::RepositoryFolders> {
    Read::call::<calls::ListRepositoryFolders>(
        ReadKey::new("repositoryFolders")
            .of(project_id.to_owned())
            .of(repository_id.to_owned()),
        althar_contract::ListRepositoryFoldersPayload {
            project_id: project_id.to_owned(),
            repository_id: repository_id.to_owned(),
            ..Default::default()
        },
    )
}

/// Every agent's models (`['models']`, read by `data/models.ts`'s own store in the renderer).
pub fn models() -> Read<Vec<althar_contract::AgentModels>> {
    Read::call::<calls::GetModels>(ReadKey::new("models"), NoPayload)
}

/// The agents' status (`['status']`).
pub fn status() -> Read<althar_contract::Status> {
    Read::call::<calls::Status>(ReadKey::new("status"), Default::default())
}

/// The code hosts and trackers, what is connected to each, and where each project's code is (`['connections']`).
pub fn connections() -> Read<ConnectionList> {
    Read::call::<calls::ListConnections>(ReadKey::new("connections"), ())
        .compared_by(connects_the_same)
}

/// Whether two answers show the same connections, wherever in the feed each was read.
fn connects_the_same(one: &ConnectionList, other: &ConnectionList) -> bool {
    let ConnectionList {
        connections,
        cursor: _,
        places,
        products,
        extra,
    } = one;
    *connections == other.connections
        && *places == other.places
        && *products == other.products
        && *extra == other.extra
}

/// What a connection's sign-in can do for one project's repositories there (`['connection-check', …]`): never another
/// project's answer, or one from before a repository was added.
pub fn connection_check(
    connection_id: &str,
    project: &str,
    repositories: &[String],
) -> Read<althar_contract::ConnectionCheck> {
    let mut there: Vec<String> = repositories.iter().map(|one| one.to_lowercase()).collect();
    there.sort();
    Read::call::<calls::CheckConnection>(
        ReadKey::new("connection-check")
            .of(connection_id.to_owned())
            .of(project.to_owned())
            .of(there.join(" ")),
        althar_contract::CheckConnectionPayload {
            connection_id: connection_id.to_owned(),
            project: Some(project.to_owned()),
            ..Default::default()
        },
    )
    .stale_after(Some(5 * 60_000))
}

/// A project's repositories, as this Mac has them: read again whenever the project changes (`['repositories', projectId]`).
pub fn repositories(project_id: &str) -> Read<Vec<althar_contract::ProjectRepository>> {
    Read::call::<calls::GetRepositories>(
        ReadKey::new("repositories").of(project_id.to_owned()),
        althar_contract::GetRepositoriesPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// A code host connection's repositories, to clone one (`['host-repositories', connectionId]`).
pub fn host_repositories(connection_id: &str) -> Read<Vec<althar_contract::HostRepository>> {
    Read::call::<calls::ListHostRepositories>(
        ReadKey::new("host-repositories").of(connection_id.to_owned()),
        althar_contract::ListHostRepositoriesPayload {
            connection_id: connection_id.to_owned(),
            ..Default::default()
        },
    )
    .stale_after(Some(60_000))
}

/// What a connection was let reach, asked beside its list and kept as long (`['host-reach', connectionId]`).
pub fn host_reach(connection_id: &str) -> Read<althar_contract::HostReach> {
    Read::call::<calls::ReadHostReach>(
        ReadKey::new("host-reach").of(connection_id.to_owned()),
        althar_contract::ReadHostReachPayload {
            connection_id: connection_id.to_owned(),
            ..Default::default()
        },
    )
    .stale_after(Some(60_000))
}

/// The person's Althar account, as the runtime keeps it (`['cloudAccount']`).
pub fn cloud_account() -> Read<althar_contract::CloudAccount> {
    Read::call::<calls::GetCloudAccount>(ReadKey::new("cloudAccount"), NoPayload)
}

/// The ways the person signs in to their Althar account (`['cloudSignInWays']`).
pub fn cloud_sign_in_ways() -> Read<althar_contract::CloudSignInWays> {
    Read::call::<calls::GetCloudSignInWays>(ReadKey::new("cloudSignInWays"), NoPayload)
}

/// How the workspace's relay stands, reaching it from anywhere (`['relay', 'reach']`): never fresh.
pub fn relay_reach() -> Read<althar_contract::RelayReach> {
    Read::call::<calls::GetRelayReach>(ReadKey::new("relay").and("reach"), NoPayload)
        .stale_after(Some(0))
}

/// Where the person is signed in to their Althar account (`['cloudPlaces']`).
pub fn cloud_places() -> Read<Vec<althar_contract::CloudPlace>> {
    Read::call::<calls::GetCloudPlaces>(ReadKey::new("cloudPlaces"), NoPayload)
}

/// How long the finder's catalog is fresh, and kept (`catalog.ts`' `freshness`), in milliseconds.
const SEARCH_FRESH: u64 = 30_000;

/// What the workspace finds for a query (`['searchDocuments', input]`, `catalogKey` and the input): its first answer, from
/// where an older workspace's pages are told apart (`search_documents_legacy`). The query is sent as given: its text cut to
/// what the workspace takes is the caller's.
pub fn search_documents(
    input: &althar_contract::FinderQuery,
) -> Read<althar_contract::SearchDocuments> {
    let key = serde_json::to_string(input).unwrap_or_default();
    Read::call::<calls::GetSearchDocuments>(
        ReadKey::new("searchDocuments").and(&key),
        althar_contract::GetSearchDocumentsPayload {
            search: Some(input.clone()),
            ..Default::default()
        },
    )
    .stale_after(Some(SEARCH_FRESH))
    .kept_for(Some(SEARCH_FRESH))
    .given_up()
}

/// An older workspace's whole catalog, page by page, shared while the palette is in use (`['searchDocuments', 'legacy']`).
pub fn search_documents_legacy() -> Read<Vec<althar_contract::SearchDocument>> {
    Read::new(
        ReadKey::new("searchDocuments").and("legacy"),
        |calls, lane| {
            let calls = calls.clone();
            Box::pin(async move {
                let mut documents = Vec::new();
                let mut after: Option<String> = None;
                loop {
                    let page = calls
                        .call_in::<calls::GetSearchDocuments>(
                            althar_contract::GetSearchDocumentsPayload {
                                after: after.clone(),
                                ..Default::default()
                            },
                            lane,
                        )
                        .await?;
                    documents.extend(page.documents);
                    match page.next {
                        Some(next) => after = Some(next),
                        None => return Ok(documents),
                    }
                }
            })
        },
    )
    .stale_after(Some(SEARCH_FRESH))
    .kept_for(Some(SEARCH_FRESH))
}

/// The files of a thread's folder the finder finds by name (`['searchFiles', threadId]`), fresh for half a minute.
pub fn search_files(thread_id: &str) -> Read<althar_contract::GetSearchFilesSuccess> {
    Read::call::<calls::GetSearchFiles>(
        ReadKey::new("searchFiles").of(thread_id.to_owned()),
        althar_contract::GetSearchFilesPayload {
            thread_id: thread_id.to_owned(),
            ..Default::default()
        },
    )
    .stale_after(Some(SEARCH_FRESH))
}

/// The tasks the person pinned in a project's place, the one pinned last first (`['pins', projectId]`).
pub fn pins(project_id: &str) -> Read<Vec<String>> {
    Read::call::<calls::GetPins>(
        ReadKey::new("pins").of(project_id.to_owned()),
        althar_contract::GetPinsPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// What a command printed, kept (`['output', threadId, itemId]`).
pub fn output(thread_id: &str, item_id: &str) -> Read<althar_contract::OutputText> {
    Read::call::<calls::ReadOutput>(
        ReadKey::new("output")
            .of(thread_id.to_owned())
            .of(item_id.to_owned()),
        althar_contract::ReadOutputPayload {
            thread_id: thread_id.to_owned(),
            item_id: item_id.to_owned(),
            ..Default::default()
        },
    )
    .kept_for(Some(FIVE_MINUTES))
}

/// A document an agent wrote, as it was after the thread's last call that touched it
/// (`['document', threadId, path, version]`).
pub fn document(thread_id: &str, path: &str, version: &str) -> Read<althar_contract::DocumentText> {
    Read::call::<calls::ReadDocument>(
        ReadKey::new("document")
            .of(thread_id.to_owned())
            .of(path.to_owned())
            .of(version.to_owned()),
        althar_contract::ReadDocumentPayload {
            thread_id: thread_id.to_owned(),
            path: path.to_owned(),
            ..Default::default()
        },
    )
    .kept_for(Some(FIVE_MINUTES))
}

/// A CSV or TSV's page of rows, from its start or `after` the last (`['table', threadId, path, version, byte]`).
pub fn table(
    thread_id: &str,
    path: &str,
    version: &str,
    after: Option<althar_contract::TablePlace>,
) -> Read<althar_contract::TablePage> {
    Read::call::<calls::ReadTable>(
        ReadKey::new("table")
            .of(thread_id.to_owned())
            .of(path.to_owned())
            .of(version.to_owned())
            .of(after.as_ref().map_or(0, |after| after.byte).to_string()),
        althar_contract::ReadTablePayload {
            thread_id: thread_id.to_owned(),
            path: path.to_owned(),
            after,
            ..Default::default()
        },
    )
    .kept_for(Some(FIVE_MINUTES))
}

/// How many rows that table has, read to its end for them, as it was at `version`
/// (`['tableRows', threadId, path, version]`).
pub fn table_rows(
    thread_id: &str,
    path: &str,
    version: &str,
) -> Read<althar_contract::CountTableRowsSuccess> {
    Read::call::<calls::CountTableRows>(
        ReadKey::new("tableRows")
            .of(thread_id.to_owned())
            .of(path.to_owned())
            .of(version.to_owned()),
        althar_contract::CountTableRowsPayload {
            thread_id: thread_id.to_owned(),
            path: path.to_owned(),
            ..Default::default()
        },
    )
    .kept_for(Some(FIVE_MINUTES))
}

/// How long what a thread's parts read is kept once nothing shows it.
const FIVE_MINUTES: u64 = 5 * 60_000;

/// How much of each plan is left (`['planUsage']`), as last read; the feed keeps it whole as it changes.
pub fn plan_usage() -> Read<althar_contract::PlanUsage> {
    Read::call::<calls::GetPlanUsage>(
        ReadKey::new("planUsage"),
        althar_contract::GetPlanUsagePayload::default(),
    )
}

/// This computer, and where its person's chats on no project are kept (`['machine']`).
pub fn machine() -> Read<althar_contract::Machine> {
    Read::call::<calls::GetMachine>(ReadKey::new("machine"), NoPayload)
}

/// How many agents work at once on this computer, and how many may for now (`['places']`).
pub fn places() -> Read<althar_contract::Places> {
    Read::call::<calls::GetPlaces>(ReadKey::new("places"), NoPayload)
}

/// What agents changed of Althar's settings, or of a project's (`['settingChanges', projectId]`), while it stands as
/// they left it.
pub fn setting_changes(project_id: Option<&str>) -> Read<Vec<althar_contract::SettingChanged>> {
    Read::call::<calls::GetSettingChanges>(
        ReadKey::new("settingChanges").of(project_id.map(str::to_owned)),
        althar_contract::GetSettingChangesPayload {
            project_id: project_id.map(str::to_owned),
            extra: Default::default(),
        },
    )
}

/// Finished tasks' folders on the workspace's disk (`['folders']`), and that disk.
pub fn folders() -> Read<althar_contract::TaskFolders> {
    Read::call::<calls::GetTaskFolders>(ReadKey::new("folders"), NoPayload)
}

/// How hard the workspace's computer works (`['load']`), and its last two minutes.
pub fn load() -> Read<althar_contract::Load> {
    Read::call::<calls::GetLoad>(ReadKey::new("load"), NoPayload)
}

/// The workspace's workers (`['workers']`), each as it stands now.
pub fn workers() -> Read<althar_contract::WorkspaceWorkers> {
    Read::call::<calls::GetWorkers>(ReadKey::new("workers"), NoPayload)
}

#[cfg(test)]
mod tests {
    use althar_contract::{FeedPositions, ProjectSummary};

    use super::*;

    /// Every change of the workspace moves where the feed stands: read again after one of another project's, an answer says
    /// what it said. What it lists is compared whole.
    #[test]
    fn an_answer_read_further_on_in_the_feed_says_the_same() {
        let project = serde_json::json!({
            "id": "p1", "name": "One", "slug": "one", "ink": "teal", "lastWorkAt": null, "onlyAccounts": null,
            "repositories": [], "repository": null, "rotateAccounts": false, "running": 0, "tasks": 0,
            "usageLimit": "ask", "working": 0, "worktrees": null, "yours": 0,
        });
        let project: ProjectSummary = serde_json::from_value(project).expect("a project");
        let listed = ProjectList {
            cursor: 1,
            projects: vec![project],
            ..Default::default()
        };
        let mut later = ProjectList {
            cursor: 2,
            positions: Some(FeedPositions::default()),
            ..listed.clone()
        };
        assert!(lists_the_same(&listed, &later));
        later.projects[0].name = "Renamed".into();
        assert!(!lists_the_same(&listed, &later));

        let home = HomeSnapshot::default();
        let mut later = HomeSnapshot {
            cursor: 2,
            positions: Some(FeedPositions::default()),
            ..home.clone()
        };
        assert!(tells_the_same(&home, &later));
        later.looked = Some("2026-01-01T00:00:00.000Z".into());
        assert!(!tells_the_same(&home, &later));

        let connected = ConnectionList::default();
        let mut later = ConnectionList {
            cursor: 2,
            ..connected.clone()
        };
        assert!(connects_the_same(&connected, &later));
        later.extra.insert("more".into(), true.into());
        assert!(!connects_the_same(&connected, &later));
    }
}
