//! One check, everywhere: may this principal do this, here? The cloud asks it of organization actions and every home
//! asks it of project ones, from the same access list and this same code, so both answer alike.
//!
//! Access only adds up: a person's grants, their teams' grants, their team's default and the organization's base access
//! combine, and the highest wins. There are no deny rules. Membership counts upward (someone in FX Manager also counts
//! as in Markets, which it sits in); administration reaches downward (an admin of Markets runs FX Manager's projects).

use std::collections::{HashMap, HashSet};

use serde::{Serialize, Serializer};

use crate::catalog::{Permission, Scope};
use crate::list::{AccessList, Grant, Person, Project, Team};
use crate::roles::{ANY_TASK_FROM, ProjectAccess, TEAM_ADMIN, higher};
use crate::time;

/// A list made ready to answer from: everything found by id. Where a list names an id twice, the later one counts.
#[derive(Clone, Debug)]
pub struct Index {
    pub list: AccessList,
    /// Milliseconds since the epoch.
    pub expires_at: i64,
    people: HashMap<String, usize>,
    service_accounts: HashSet<String>,
    teams: HashMap<String, usize>,
    projects: HashMap<String, usize>,
    grants: HashMap<String, Vec<usize>>,
    /// Each team with the teams above it, itself first.
    ancestry: HashMap<String, Vec<String>>,
}

impl Index {
    pub fn new(list: AccessList) -> Index {
        let teams: HashMap<String, usize> = list
            .teams
            .iter()
            .enumerate()
            .map(|(at, team)| (team.id.clone(), at))
            .collect();
        let team = |id: &str| teams.get(id).map(|&at| &list.teams[at]);
        let mut ancestry = HashMap::new();
        for start in &list.teams {
            let mut chain: Vec<String> = Vec::new();
            let mut at: Option<&Team> = Some(start);
            // A parent named twice would loop; a list the cloud made never has one, and the walk stops at the first repeat.
            while let Some(here) = at {
                if chain.contains(&here.id) {
                    break;
                }
                chain.push(here.id.clone());
                at = here.parent.as_deref().and_then(team);
            }
            ancestry.insert(start.id.clone(), chain);
        }
        let mut grants: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, grant) in list.grants.iter().enumerate() {
            grants.entry(grant.project.clone()).or_default().push(at);
        }
        Index {
            // Decoded lists hold only instants that exist.
            expires_at: time::parse(&list.expires_at).unwrap_or(i64::MIN),
            people: list
                .people
                .iter()
                .enumerate()
                .map(|(at, person)| (person.id.clone(), at))
                .collect(),
            service_accounts: list
                .service_accounts
                .iter()
                .map(|account| account.id.clone())
                .collect(),
            projects: list
                .projects
                .iter()
                .enumerate()
                .map(|(at, project)| (project.id.clone(), at))
                .collect(),
            teams,
            grants,
            ancestry,
            list,
        }
    }

    pub fn person(&self, id: &str) -> Option<&Person> {
        self.people.get(id).map(|&at| &self.list.people[at])
    }

    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.get(id).map(|&at| &self.list.projects[at])
    }

    pub fn team(&self, id: &str) -> Option<&Team> {
        self.teams.get(id).map(|&at| &self.list.teams[at])
    }

    /// The team with the teams above it, itself first; empty for a team not on the list.
    pub fn ancestry(&self, team: &str) -> &[String] {
        self.ancestry.get(team).map_or(&[], Vec::as_slice)
    }

    /// Each team on the list with the teams above it, in the list's order, a team named twice once.
    pub fn ancestries(&self) -> Vec<(&str, &[String])> {
        let mut seen = HashSet::new();
        self.list
            .teams
            .iter()
            .filter(|team| seen.insert(team.id.as_str()))
            .map(|team| (team.id.as_str(), self.ancestry(&team.id)))
            .collect()
    }

    fn grants_on(&self, project: &str) -> impl Iterator<Item = &Grant> {
        self.grants
            .get(project)
            .into_iter()
            .flatten()
            .map(|&at| &self.list.grants[at])
    }

    fn expired(&self, now: f64) -> bool {
        now >= self.expires_at as f64
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Actor {
    Person(String),
    ServiceAccount(String),
}

impl Actor {
    pub fn id(&self) -> &str {
        match self {
            Actor::Person(id) | Actor::ServiceAccount(id) => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub actor: Actor,
    pub permission: Permission,
    /// For a project permission.
    pub project: Option<String>,
    /// For a team permission.
    pub team: Option<String>,
    /// For a permission that comes as `own` or `any`: who owns the task it acts on.
    pub task_owner: Option<String>,
    /// For a permission that changes repositories: every repository the action changes. An empty list changes none.
    pub repositories: Option<Vec<String>>,
    /// Milliseconds since the epoch, from the caller's clock.
    pub now: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The list is past its expiry: the home waits for a new one.
    ListExpired,
    /// Not on this home's list.
    UnknownActor,
    /// No such project, or none the actor can see: the caller answers "not found", never "forbidden".
    NotFound,
    UnknownTeam,
    /// A service account asked for a permission only a person's word gives.
    NeedsPerson,
    NotPermitted,
    /// An `own` permission, on someone else's task.
    OthersTask,
    /// A grant limited to some repositories, and the action changes another or doesn't say which.
    RepositoryNotWritable,
    /// The request named no project for a project permission, or no team for a team one.
    NoScope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    Refused(Refusal),
}

impl Serialize for Decision {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire {
            allowed: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            reason: Option<Refusal>,
        }
        match self {
            Decision::Allowed => Wire {
                allowed: true,
                reason: None,
            },
            Decision::Refused(reason) => Wire {
                allowed: false,
                reason: Some(*reason),
            },
        }
        .serialize(serializer)
    }
}

use Decision::{Allowed, Refused};

/// Every team the person counts as in: those they belong to and every team above those, in the order first met.
pub fn teams_of(index: &Index, person: &Person) -> Vec<String> {
    let mut seen = HashSet::new();
    person
        .teams
        .iter()
        .flat_map(|membership| index.ancestry(&membership.team))
        .filter(|team| seen.insert(team.as_str()))
        .cloned()
        .collect()
}

/// Whether the person administers this team: an admin of it, or of a team above it.
fn administers(index: &Index, person: &Person, team: &str) -> bool {
    let above = index.ancestry(team);
    person
        .teams
        .iter()
        .any(|membership| membership.admin && above.contains(&membership.team))
}

fn live(grant: &Grant, now: f64) -> bool {
    grant
        .expires_at
        .as_deref()
        .is_none_or(|at| time::parse(at).is_some_and(|at| at as f64 > now))
}

/// Which repositories: all of them, or these, in the order first named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repositories {
    All,
    Only(Vec<String>),
}

impl Repositories {
    fn allows(&self, repository: &str) -> bool {
        match self {
            Repositories::All => true,
            Repositories::Only(repositories) => repositories.iter().any(|r| r == repository),
        }
    }
}

impl Serialize for Repositories {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Repositories::All => serializer.serialize_str("all"),
            Repositories::Only(repositories) => repositories.serialize(serializer),
        }
    }
}

/// What someone may do on one project, and which of its repositories their work may change and read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reach {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<ProjectAccess>,
    pub writes: Repositories,
    pub reads: Repositories,
}

const NONE: Reach = Reach {
    access: None,
    writes: Repositories::Only(Vec::new()),
    reads: Repositories::Only(Vec::new()),
};

/// What a reach adds up to so far.
#[derive(Default)]
struct Adding {
    access: Option<ProjectAccess>,
    writes_all: bool,
    reads_all: bool,
    writes: Vec<String>,
}

impl Adding {
    /// Access that reaches every repository: a role, a team's default, base access or a grant without limits.
    fn unlimited(&mut self, level: Option<ProjectAccess>) {
        let Some(level) = level else { return };
        self.access = higher(self.access, Some(level));
        self.reads_all = true;
        if level >= ProjectAccess::Contribute {
            self.writes_all = true;
        }
    }
}

pub fn reach_of(index: &Index, actor: &Actor, project: &Project, now: f64) -> Reach {
    let mut adding = Adding::default();
    let principals: Vec<String> = match actor {
        Actor::Person(id) => {
            let Some(person) = index.person(id) else {
                return NONE;
            };
            let counted = teams_of(index, person);
            if !project.private {
                if person.role.is_some_and(|role| role.admin_on_projects()) {
                    adding.unlimited(Some(ProjectAccess::Admin));
                }
                if let Some(team) = &project.team {
                    if administers(index, person, team) {
                        adding.unlimited(Some(ProjectAccess::Admin));
                    }
                    if counted.contains(team) {
                        adding.unlimited(index.team(team).and_then(|team| team.default_access));
                    }
                }
                if person.role.is_some_and(|role| role.holds_seat()) {
                    adding.unlimited(index.list.base_access);
                }
            }
            std::iter::once(person.id.clone()).chain(counted).collect()
        }
        Actor::ServiceAccount(id) => {
            if !index.service_accounts.contains(id) {
                return NONE;
            }
            vec![id.clone()]
        }
    };
    for grant in index.grants_on(&project.id) {
        if !live(grant, now) || !principals.iter().any(|p| p == grant.principal.id()) {
            continue;
        }
        let Some(limited) = &grant.writes else {
            adding.unlimited(Some(grant.access));
            continue;
        };
        adding.access = higher(adding.access, Some(grant.access));
        if grant.access >= ProjectAccess::Contribute {
            for repository in limited {
                if !adding.writes.contains(repository) {
                    adding.writes.push(repository.clone());
                }
            }
        }
        if grant.reads_others {
            adding.reads_all = true;
        }
    }
    if adding.access.is_none() {
        return NONE;
    }
    Reach {
        access: adding.access,
        reads: if adding.reads_all {
            Repositories::All
        } else {
            Repositories::Only(adding.writes.clone())
        },
        writes: if adding.writes_all {
            Repositories::All
        } else {
            Repositories::Only(adding.writes)
        },
    }
}

fn project_decision(index: &Index, request: &Request) -> Decision {
    let Some(project) = &request.project else {
        return Refused(Refusal::NoScope);
    };
    let Some(project) = index.project(project) else {
        return Refused(Refusal::NotFound);
    };
    let reach = reach_of(index, &request.actor, project, request.now);
    let Some(access) = reach.access else {
        return Refused(Refusal::NotFound);
    };
    if !access.allows(request.permission) {
        return Refused(Refusal::NotPermitted);
    }
    let info = request.permission.info();
    if info.qualified
        && access < ANY_TASK_FROM
        && request.task_owner.as_deref() != Some(request.actor.id())
    {
        return Refused(Refusal::OthersTask);
    }
    if info.writes {
        let writable = match &request.repositories {
            Some(repositories) => repositories
                .iter()
                .all(|repository| reach.writes.allows(repository)),
            None => reach.writes == Repositories::All,
        };
        if !writable {
            return Refused(Refusal::RepositoryNotWritable);
        }
    }
    Allowed
}

fn team_decision(index: &Index, person: &Person, team: &str, permission: Permission) -> Decision {
    if index.team(team).is_none() {
        return Refused(Refusal::UnknownTeam);
    }
    if person.role.is_some_and(|role| role.admin_on_projects()) {
        return Allowed;
    }
    if administers(index, person, team) && TEAM_ADMIN.contains(&permission) {
        return Allowed;
    }
    let member = teams_of(index, person).iter().any(|t| t == team);
    if permission == Permission::TeamView && member {
        return Allowed;
    }
    if permission == Permission::ProjectsCreate && member && index.list.members_may_create_projects
    {
        return Allowed;
    }
    Refused(Refusal::NotPermitted)
}

fn organization_decision(index: &Index, person: &Person, permission: Permission) -> Decision {
    let Some(role) = person.role else {
        return Refused(Refusal::NotPermitted);
    };
    if role.permissions().contains(&permission) {
        return Allowed;
    }
    if permission == Permission::MembersInvite
        && role == crate::roles::OrganizationRole::Member
        && index.list.members_may_invite
    {
        return Allowed;
    }
    // Making a project owned by the organization itself, rather than a team.
    if permission == Permission::ProjectsCreate && role.admin_on_projects() {
        return Allowed;
    }
    Refused(Refusal::NotPermitted)
}

pub fn authorize(index: &Index, request: &Request) -> Decision {
    if index.expired(request.now) {
        return Refused(Refusal::ListExpired);
    }
    let info = request.permission.info();
    let person = match &request.actor {
        Actor::ServiceAccount(id) => {
            if !index.service_accounts.contains(id) {
                return Refused(Refusal::UnknownActor);
            }
            if info.word {
                return Refused(Refusal::NeedsPerson);
            }
            return if info.scope == Scope::Project {
                project_decision(index, request)
            } else {
                Refused(Refusal::NotPermitted)
            };
        }
        Actor::Person(id) => match index.person(id) {
            Some(person) => person,
            None => return Refused(Refusal::UnknownActor),
        },
    };
    match (info.scope, &request.team) {
        (Scope::Project, _) => project_decision(index, request),
        (Scope::Team, Some(team)) => team_decision(index, person, team, request.permission),
        _ => organization_decision(index, person, request.permission),
    }
}

/// The projects someone can see at all, in the list's order: what a member's change feed carries.
pub fn visible_projects(index: &Index, actor: &Actor, now: f64) -> Vec<String> {
    if index.expired(now) {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    index
        .list
        .projects
        .iter()
        .filter(|project| reach_of(index, actor, project, now).access.is_some())
        .filter(|project| seen.insert(project.id.as_str()))
        .map(|project| project.id.clone())
        .collect()
}

/// Whether a person takes a seat: an owner, admin or member, or a guest who can change something somewhere.
pub fn holds_seat(index: &Index, person: &str, now: f64) -> bool {
    let Some(found) = index.person(person) else {
        return false;
    };
    if let Some(role) = found.role {
        return role.holds_seat();
    }
    let actor = Actor::Person(person.to_owned());
    index.list.projects.iter().any(|project| {
        reach_of(index, &actor, project, now)
            .access
            .is_some_and(|access| access >= ProjectAccess::Contribute)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::decode_list;
    use crate::list::fixtures::{id, northbank};

    fn index() -> Index {
        Index::new(decode_list(&northbank(), "").unwrap())
    }

    const NOW: f64 = 1_764_158_400_000.0;

    fn ask(index: &Index, actor: Actor, permission: &str, project: Option<u32>) -> Decision {
        authorize(
            index,
            &Request {
                actor,
                permission: Permission::from_name(permission).unwrap(),
                project: project.map(|n| id("proj", n)),
                team: None,
                task_owner: None,
                repositories: Some(Vec::new()),
                now: NOW,
            },
        )
    }

    fn person(n: u32) -> Actor {
        Actor::Person(id("act", n))
    }

    #[test]
    fn answers_northbank_as_the_typescript_tests_do() {
        let index = index();
        assert_eq!(ask(&index, person(2), "tasks.run", Some(1)), Allowed);
        assert_eq!(
            ask(&index, person(7), "project.view", Some(1)),
            Refused(Refusal::NotFound)
        );
        assert_eq!(
            ask(&index, person(1), "project.view", Some(3)),
            Refused(Refusal::NotFound)
        );
        assert_eq!(
            ask(&index, person(2), "terminals.use", Some(1)),
            Refused(Refusal::NotPermitted)
        );
        assert_eq!(
            ask(
                &index,
                Actor::ServiceAccount(id("svc", 1)),
                "changes.merge",
                Some(1)
            ),
            Refused(Refusal::NeedsPerson)
        );
        assert_eq!(ask(&index, person(6), "billing.manage", None), Allowed);
        assert_eq!(
            ask(&index, person(9), "project.view", Some(1)),
            Refused(Refusal::UnknownActor)
        );
        let fx = index.project(&id("proj", 1)).unwrap().clone();
        assert_eq!(
            reach_of(&index, &person(4), &fx, NOW),
            Reach {
                access: Some(ProjectAccess::Contribute),
                writes: Repositories::Only(vec![id("repo", 3)]),
                reads: Repositories::All,
            }
        );
        assert_eq!(
            visible_projects(&index, &person(2), NOW),
            vec![id("proj", 1), id("proj", 3)]
        );
        assert!(holds_seat(&index, &id("act", 5), NOW));
        assert!(!holds_seat(&index, &id("act", 6), NOW));
    }

    #[test]
    fn says_its_decisions_as_the_wire_has_them() {
        assert_eq!(
            serde_json::to_string(&Allowed).unwrap(),
            r#"{"allowed":true}"#
        );
        assert_eq!(
            serde_json::to_string(&Refused(Refusal::OthersTask)).unwrap(),
            r#"{"allowed":false,"reason":"others_task"}"#
        );
        assert_eq!(
            serde_json::to_string(&NONE).unwrap(),
            r#"{"writes":[],"reads":[]}"#
        );
    }

    fn request(actor: Actor, permission: &str) -> Request {
        Request {
            actor,
            permission: Permission::from_name(permission).unwrap(),
            project: None,
            team: None,
            task_owner: None,
            repositories: Some(Vec::new()),
            now: NOW,
        }
    }

    #[test]
    fn a_grant_limited_to_some_repositories_changes_those_alone() {
        let index = index();
        // Sofia reaches FX Manager's project by a grant that writes the third repository only.
        let run = |repositories: Option<Vec<String>>| {
            authorize(
                &index,
                &Request {
                    project: Some(id("proj", 1)),
                    repositories,
                    ..request(person(4), "tasks.run")
                },
            )
        };
        assert_eq!(run(Some(vec![id("repo", 3)])), Allowed);
        assert_eq!(
            run(Some(vec![id("repo", 3), id("repo", 1)])),
            Refused(Refusal::RepositoryNotWritable)
        );
        // An action that doesn't say what it changes may change anything.
        assert_eq!(run(None), Refused(Refusal::RepositoryNotWritable));
        // Ana's team's default access reaches every repository, said or not.
        for repositories in [None, Some(vec![id("repo", 1)])] {
            let ana = Request {
                project: Some(id("proj", 1)),
                repositories,
                ..request(person(2), "changes.ship")
            };
            assert_eq!(authorize(&index, &ana), Allowed);
        }
    }

    #[test]
    fn limited_grants_add_their_repositories_once_each_in_the_order_first_named() {
        let mut value = northbank();
        let grant = |n: u32, access: &str, writes: Vec<String>| {
            serde_json::json!({ "id": id("grant", n), "principal": { "kind": "person", "id": id("act", 4) },
                                "project": id("proj", 1), "access": access, "writes": writes, "readsOthers": false,
                                "expiresAt": null })
        };
        let grants = value["grants"].as_array_mut().unwrap();
        grants.push(grant(5, "contribute", vec![id("repo", 1), id("repo", 3)]));
        // A grant to view writes nothing, whatever it names.
        grants.push(grant(6, "view", vec![id("repo", 2)]));
        let index = Index::new(decode_list(&value, "").unwrap());
        let fx = index.project(&id("proj", 1)).unwrap();
        assert_eq!(
            reach_of(&index, &person(4), fx, NOW).writes,
            Repositories::Only(vec![id("repo", 3), id("repo", 1)])
        );
    }

    #[test]
    fn a_team_admin_is_admin_on_the_projects_of_their_team_and_the_teams_inside_it() {
        let index = index();
        let project = |n| index.project(&id("proj", n)).unwrap();
        // Ben administers FX Manager; Ada administers Markets, which Payments sits in.
        assert_eq!(
            reach_of(&index, &person(3), project(1), NOW).access,
            Some(ProjectAccess::Admin)
        );
        assert_eq!(
            reach_of(&index, &person(8), project(2), NOW).access,
            Some(ProjectAccess::Admin)
        );
        // Administration reaches down, never across, and a private project is reached by its grants alone.
        assert_eq!(reach_of(&index, &person(3), project(2), NOW), NONE);
        assert_eq!(reach_of(&index, &person(3), project(3), NOW), NONE);
    }

    #[test]
    fn a_team_is_seen_by_the_people_in_it_and_run_by_its_admins_and_those_above() {
        let index = index();
        let on = |actor: Actor, permission: &str, team: u32| {
            authorize(
                &index,
                &Request {
                    team: Some(id("team", team)),
                    ..request(actor, permission)
                },
            )
        };
        // Ana, in FX Manager, counts as in Markets too, but not in Payments beside it.
        assert_eq!(on(person(2), "team.view", 2), Allowed);
        assert_eq!(on(person(2), "team.view", 1), Allowed);
        assert_eq!(
            on(person(2), "team.view", 3),
            Refused(Refusal::NotPermitted)
        );
        assert_eq!(
            on(person(2), "team.manage", 2),
            Refused(Refusal::NotPermitted)
        );
        // Northbank lets its members make projects for their teams.
        assert_eq!(on(person(2), "projects.create", 2), Allowed);
        assert_eq!(
            on(person(7), "projects.create", 2),
            Refused(Refusal::NotPermitted)
        );
        // Ada administers Markets and so FX Manager; Ben, FX Manager alone.
        assert_eq!(on(person(8), "team.manage", 2), Allowed);
        assert_eq!(on(person(3), "team.members.manage", 2), Allowed);
        assert_eq!(
            on(person(3), "team.manage", 1),
            Refused(Refusal::NotPermitted)
        );
        // The owner runs every team, and none that isn't on the list.
        assert_eq!(on(person(1), "team.spend.manage", 4), Allowed);
        assert_eq!(
            on(person(1), "team.view", 99),
            Refused(Refusal::UnknownTeam)
        );
    }

    #[test]
    fn members_invite_and_make_projects_only_where_the_organization_lets_them() {
        let mut value = northbank();
        value["membersMayCreateProjects"] = serde_json::json!(false);
        let index = Index::new(decode_list(&value, "").unwrap());
        let on_team = Request {
            team: Some(id("team", 2)),
            ..request(person(2), "projects.create")
        };
        assert_eq!(authorize(&index, &on_team), Refused(Refusal::NotPermitted));
        assert_eq!(
            authorize(&index, &request(person(2), "members.invite")),
            Refused(Refusal::NotPermitted)
        );
        value["membersMayInvite"] = serde_json::json!(true);
        let index = Index::new(decode_list(&value, "").unwrap());
        assert_eq!(
            authorize(&index, &request(person(2), "members.invite")),
            Allowed
        );
        // A guest has no role to invite with, and a billing manager isn't a member.
        assert_eq!(
            authorize(&index, &request(person(5), "members.invite")),
            Refused(Refusal::NotPermitted)
        );
        assert_eq!(
            authorize(&index, &request(person(6), "members.invite")),
            Refused(Refusal::NotPermitted)
        );
        // A project the organization owns, with no team, is the owner's and admins' to make.
        assert_eq!(
            authorize(&index, &request(person(1), "projects.create")),
            Allowed
        );
        assert_eq!(
            authorize(&index, &request(person(2), "projects.create")),
            Refused(Refusal::NotPermitted)
        );
    }

    #[test]
    fn stops_at_a_team_that_names_itself_as_an_ancestor() {
        let mut value = northbank();
        value["teams"][0]["parent"] = serde_json::json!(id("team", 2));
        let index = Index::new(decode_list(&value, "").unwrap());
        assert_eq!(
            index.ancestry(&id("team", 2)),
            [id("team", 2), id("team", 1)]
        );
    }
}
