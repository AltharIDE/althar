//! The access list Althar Cloud compiles for one home: who may act there, through which teams and grants, on which
//! projects. The cloud signs it (`sign.rs`); the home keeps the newest one it has verified and checks every call against
//! it, so members keep working while the cloud is out of reach, until the list expires. Althar Cloud's sync service
//! applies the same list to calls for projects in the cloud.
//!
//! Ids follow the identities every client already uses: a kind's prefix, an underscore and 32 lowercase hex digits.

use serde::Serialize;
use serde_json::Value;

use crate::decode::{
    Decoded, array, boolean, bounded, field, id, inner, made_of, malformed, nullable, object,
    one_of, string, whole,
};
use crate::roles::{OrganizationRole, ProjectAccess};
use crate::time;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessList {
    /// The permission catalog it was compiled for (`catalog.rs`).
    pub catalog: i64,
    pub home: String,
    pub organization: String,
    /// Rises with every change; a home never goes back to a lower one.
    pub revision: i64,
    pub issued_at: String,
    /// A home that can't reach the cloud keeps serving until here, then refuses members until a new list comes.
    pub expires_at: String,
    /// What every member, but not a guest, gets on every project that isn't private. None: nothing.
    pub base_access: Option<ProjectAccess>,
    /// Whether members may invite people, and make projects in the teams they belong to.
    pub members_may_invite: bool,
    pub members_may_create_projects: bool,
    pub teams: Vec<Team>,
    pub functions: Vec<WorkFunction>,
    pub people: Vec<Person>,
    pub service_accounts: Vec<ServiceAccount>,
    pub projects: Vec<Project>,
    pub grants: Vec<Grant>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    pub id: String,
    pub name: String,
    /// The team it sits in; None for a team directly under the organization, which is the top team.
    pub parent: Option<String>,
    /// What its own members, and the members of the teams inside it, get on the projects it owns. None: nothing.
    pub default_access: Option<ProjectAccess>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkFunction {
    pub id: String,
    pub name: String,
    /// A team's own function, for its projects; None for one of the organization's.
    pub team: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TeamMembership {
    pub team: String,
    pub admin: bool,
}

/// A passkey whose assertion the home accepts as the person's word for the irreversible list.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Passkey {
    pub credential_id: String,
    /// COSE public key, unpadded base64url.
    pub public_key: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub name: String,
    /// None for a guest: someone with access to particular projects only.
    pub role: Option<OrganizationRole>,
    pub teams: Vec<TeamMembership>,
    /// The person's functions in the organization.
    pub functions: Vec<String>,
    /// Per project, where the person's functions differ there ("on FX Manager I'm QA").
    pub project_functions: Vec<ProjectFunctions>,
    pub passkeys: Vec<Passkey>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ProjectFunctions {
    pub project: String,
    pub functions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ServiceAccount {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Project {
    pub id: String,
    /// The one team it belongs to; None for the organization itself. Its setup follows this team and those above it.
    pub team: Option<String>,
    /// Only grants reach a private project: not base access, a team's default, or an organization admin's role.
    pub private: bool,
}

/// Who a grant is to. Each kind's id has its own prefix, so an id alone says whose it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Principal {
    Person { id: String },
    Team { id: String },
    ServiceAccount { id: String },
}

impl Principal {
    pub fn id(&self) -> &str {
        match self {
            Principal::Person { id }
            | Principal::Team { id }
            | Principal::ServiceAccount { id } => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub id: String,
    pub principal: Principal,
    pub project: String,
    pub access: ProjectAccess,
    /// None: every repository. Otherwise the only repositories its work may change ("writing only to fx-design").
    pub writes: Option<Vec<String>>,
    /// With `writes` set, whether it may still read the project's other repositories.
    pub reads_others: bool,
    /// None: until revoked.
    pub expires_at: Option<String>,
}

pub const ORGANIZATION_ROLES: &[(&str, OrganizationRole)] = &[
    ("owner", OrganizationRole::Owner),
    ("admin", OrganizationRole::Admin),
    ("member", OrganizationRole::Member),
    ("billing_manager", OrganizationRole::BillingManager),
    ("auditor", OrganizationRole::Auditor),
];

pub const PROJECT_ACCESS: &[(&str, ProjectAccess)] = &[
    ("view", ProjectAccess::View),
    ("contribute", ProjectAccess::Contribute),
    ("maintain", ProjectAccess::Maintain),
    ("admin", ProjectAccess::Admin),
];

/// UTC, with milliseconds, as every timestamp Althar records, and a moment that exists.
pub fn instant(value: &Value, at: &str) -> Decoded<String> {
    let text = string(value, at)?;
    if time::parse(&text).is_none() {
        return malformed(at, "not an instant");
    }
    Ok(text)
}

fn name(value: &Value, at: &str) -> Decoded<String> {
    bounded(value, at, 1, 200)
}

fn base64url(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

pub fn decode_list(value: &Value, at: &str) -> Decoded<AccessList> {
    let map = object(value, at)?;
    let get = |key: &str| field(map, key, at).map(|value| (value, inner(at, key)));
    let read = |key: &str, f: fn(&Value, &str) -> Decoded<String>| {
        get(key).and_then(|(value, at)| f(value, &at))
    };
    let ids =
        |key: &str, prefix: &'static str| get(key).and_then(|(value, at)| id(value, &at, prefix));
    Ok(AccessList {
        catalog: get("catalog").and_then(|(value, at)| whole(value, &at, 1))?,
        home: ids("home", "home")?,
        organization: ids("organization", "org")?,
        revision: get("revision").and_then(|(value, at)| whole(value, &at, 1))?,
        issued_at: read("issuedAt", instant)?,
        expires_at: read("expiresAt", instant)?,
        base_access: get("baseAccess").and_then(|(value, at)| nullable(value, &at, access))?,
        members_may_invite: get("membersMayInvite").and_then(|(value, at)| boolean(value, &at))?,
        members_may_create_projects: get("membersMayCreateProjects")
            .and_then(|(value, at)| boolean(value, &at))?,
        teams: get("teams").and_then(|(value, at)| array(value, &at, team))?,
        functions: get("functions").and_then(|(value, at)| array(value, &at, work_function))?,
        people: get("people").and_then(|(value, at)| array(value, &at, person))?,
        service_accounts: get("serviceAccounts")
            .and_then(|(value, at)| array(value, &at, service_account))?,
        projects: get("projects").and_then(|(value, at)| array(value, &at, project))?,
        grants: get("grants").and_then(|(value, at)| array(value, &at, grant))?,
    })
}

pub fn access(value: &Value, at: &str) -> Decoded<ProjectAccess> {
    one_of(value, at, PROJECT_ACCESS)
}

fn team(value: &Value, at: &str) -> Decoded<Team> {
    let map = object(value, at)?;
    Ok(Team {
        id: id(field(map, "id", at)?, &inner(at, "id"), "team")?,
        name: name(field(map, "name", at)?, &inner(at, "name"))?,
        parent: nullable(field(map, "parent", at)?, &inner(at, "parent"), |v, at| {
            id(v, at, "team")
        })?,
        default_access: nullable(
            field(map, "defaultAccess", at)?,
            &inner(at, "defaultAccess"),
            access,
        )?,
    })
}

fn work_function(value: &Value, at: &str) -> Decoded<WorkFunction> {
    let map = object(value, at)?;
    Ok(WorkFunction {
        id: id(field(map, "id", at)?, &inner(at, "id"), "fn")?,
        name: name(field(map, "name", at)?, &inner(at, "name"))?,
        team: nullable(field(map, "team", at)?, &inner(at, "team"), |v, at| {
            id(v, at, "team")
        })?,
    })
}

pub fn person(value: &Value, at: &str) -> Decoded<Person> {
    let map = object(value, at)?;
    let ids = |v: &Value, at: &str| id(v, at, "fn");
    Ok(Person {
        id: id(field(map, "id", at)?, &inner(at, "id"), "act")?,
        name: name(field(map, "name", at)?, &inner(at, "name"))?,
        role: nullable(field(map, "role", at)?, &inner(at, "role"), |v, at| {
            one_of(v, at, ORGANIZATION_ROLES)
        })?,
        teams: array(field(map, "teams", at)?, &inner(at, "teams"), |v, at| {
            let map = object(v, at)?;
            Ok(TeamMembership {
                team: id(field(map, "team", at)?, &inner(at, "team"), "team")?,
                admin: boolean(field(map, "admin", at)?, &inner(at, "admin"))?,
            })
        })?,
        functions: array(field(map, "functions", at)?, &inner(at, "functions"), ids)?,
        project_functions: array(
            field(map, "projectFunctions", at)?,
            &inner(at, "projectFunctions"),
            |v, at| {
                let map = object(v, at)?;
                Ok(ProjectFunctions {
                    project: id(field(map, "project", at)?, &inner(at, "project"), "proj")?,
                    functions: array(field(map, "functions", at)?, &inner(at, "functions"), ids)?,
                })
            },
        )?,
        passkeys: array(
            field(map, "passkeys", at)?,
            &inner(at, "passkeys"),
            |v, at| {
                let map = object(v, at)?;
                Ok(Passkey {
                    credential_id: made_of(
                        field(map, "credentialId", at)?,
                        &inner(at, "credentialId"),
                        16,
                        1366,
                        base64url,
                    )?,
                    public_key: made_of(
                        field(map, "publicKey", at)?,
                        &inner(at, "publicKey"),
                        16,
                        2048,
                        base64url,
                    )?,
                })
            },
        )?,
    })
}

fn service_account(value: &Value, at: &str) -> Decoded<ServiceAccount> {
    let map = object(value, at)?;
    Ok(ServiceAccount {
        id: id(field(map, "id", at)?, &inner(at, "id"), "svc")?,
        name: name(field(map, "name", at)?, &inner(at, "name"))?,
    })
}

pub fn project(value: &Value, at: &str) -> Decoded<Project> {
    let map = object(value, at)?;
    Ok(Project {
        id: id(field(map, "id", at)?, &inner(at, "id"), "proj")?,
        team: nullable(field(map, "team", at)?, &inner(at, "team"), |v, at| {
            id(v, at, "team")
        })?,
        private: boolean(field(map, "private", at)?, &inner(at, "private"))?,
    })
}

fn principal(value: &Value, at: &str) -> Decoded<Principal> {
    let map = object(value, at)?;
    let kind = field(map, "kind", at)?;
    let id_at = inner(at, "id");
    match kind.as_str() {
        Some("person") => Ok(Principal::Person {
            id: id(field(map, "id", at)?, &id_at, "act")?,
        }),
        Some("team") => Ok(Principal::Team {
            id: id(field(map, "id", at)?, &id_at, "team")?,
        }),
        Some("service_account") => Ok(Principal::ServiceAccount {
            id: id(field(map, "id", at)?, &id_at, "svc")?,
        }),
        _ => malformed(&inner(at, "kind"), "not a person, team or service account"),
    }
}

fn grant(value: &Value, at: &str) -> Decoded<Grant> {
    let map = object(value, at)?;
    Ok(Grant {
        id: id(field(map, "id", at)?, &inner(at, "id"), "grant")?,
        principal: principal(field(map, "principal", at)?, &inner(at, "principal"))?,
        project: id(field(map, "project", at)?, &inner(at, "project"), "proj")?,
        access: access(field(map, "access", at)?, &inner(at, "access"))?,
        writes: nullable(field(map, "writes", at)?, &inner(at, "writes"), |v, at| {
            array(v, at, |v, at| id(v, at, "repo"))
        })?,
        reads_others: boolean(field(map, "readsOthers", at)?, &inner(at, "readsOthers"))?,
        expires_at: nullable(
            field(map, "expiresAt", at)?,
            &inner(at, "expiresAt"),
            instant,
        )?,
    })
}

#[cfg(test)]
pub(crate) mod fixtures {
    use serde_json::{Value, json};

    /// An id of a kind, from a number: `id("team", 2)` is `team_000…002`, as the TypeScript tests make them.
    pub fn id(prefix: &str, n: u32) -> String {
        format!("{prefix}_{n:032x}")
    }

    /// Northbank, the TypeScript tests' organization: Markets holds FX Manager and Payments; Design Studio sits beside it.
    pub fn northbank() -> Value {
        let person = |n: u32, name: &str, role: Value, teams: Value, functions: Value| {
            json!({ "id": id("act", n), "name": name, "role": role, "teams": teams, "functions": functions,
                    "projectFunctions": [], "passkeys": [] })
        };
        let member = |team: u32, admin: bool| json!([{ "team": id("team", team), "admin": admin }]);
        json!({
            "catalog": 1, "home": id("home", 1), "organization": id("org", 1), "revision": 7,
            "issuedAt": "2025-11-26T11:00:00.000Z", "expiresAt": "2025-11-27T11:00:00.000Z",
            "baseAccess": null, "membersMayInvite": false, "membersMayCreateProjects": true,
            "teams": [
                { "id": id("team", 1), "name": "Markets", "parent": null, "defaultAccess": "view" },
                { "id": id("team", 2), "name": "FX Manager", "parent": id("team", 1), "defaultAccess": "contribute" },
                { "id": id("team", 3), "name": "Payments", "parent": id("team", 1), "defaultAccess": "contribute" },
                { "id": id("team", 4), "name": "Design Studio", "parent": null, "defaultAccess": "contribute" },
            ],
            "functions": [
                { "id": id("fn", 1), "name": "Frontend", "team": null },
                { "id": id("fn", 2), "name": "QA", "team": null },
                { "id": id("fn", 3), "name": "Design", "team": null },
                { "id": id("fn", 4), "name": "Quant", "team": id("team", 2) },
            ],
            "people": [
                person(1, "Olivia", json!("owner"), json!([]), json!([])),
                person(2, "Ana", json!("member"), member(2, false), json!([id("fn", 1), id("fn", 2)])),
                person(3, "Ben", json!("member"), member(2, true), json!([])),
                person(4, "Sofia", json!("member"), member(4, false), json!([id("fn", 3)])),
                person(5, "Gus", Value::Null, json!([]), json!([])),
                person(6, "Bill", json!("billing_manager"), json!([]), json!([])),
                person(7, "Pam", json!("member"), member(3, false), json!([])),
                person(8, "Ada", json!("member"), member(1, true), json!([])),
            ],
            "serviceAccounts": [{ "id": id("svc", 1), "name": "CI" }],
            "projects": [
                { "id": id("proj", 1), "team": id("team", 2), "private": false },
                { "id": id("proj", 2), "team": id("team", 3), "private": false },
                { "id": id("proj", 3), "team": id("team", 2), "private": true },
                { "id": id("proj", 4), "team": null, "private": false },
            ],
            "grants": [
                { "id": id("grant", 1), "principal": { "kind": "person", "id": id("act", 4) }, "project": id("proj", 1),
                  "access": "contribute", "writes": [id("repo", 3)], "readsOthers": true, "expiresAt": null },
                { "id": id("grant", 2), "principal": { "kind": "person", "id": id("act", 5) }, "project": id("proj", 2),
                  "access": "contribute", "writes": null, "readsOthers": false, "expiresAt": "2025-12-01T00:00:00.000Z" },
                { "id": id("grant", 3), "principal": { "kind": "service_account", "id": id("svc", 1) }, "project": id("proj", 1),
                  "access": "maintain", "writes": null, "readsOthers": false, "expiresAt": null },
                { "id": id("grant", 4), "principal": { "kind": "person", "id": id("act", 2) }, "project": id("proj", 3),
                  "access": "view", "writes": null, "readsOthers": false, "expiresAt": null },
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::fixtures::northbank;
    use super::*;

    #[test]
    fn reads_a_list_and_writes_it_back_as_it_came() {
        let list = decode_list(&northbank(), "").unwrap();
        assert_eq!(list.people[4].role, None);
        assert_eq!(serde_json::to_value(&list).unwrap(), northbank());
    }

    #[test]
    fn leaves_behind_fields_it_doesnt_know() {
        let mut value = northbank();
        value["later"] = json!(true);
        value["teams"][0]["colour"] = json!("blue");
        assert_eq!(
            serde_json::to_value(decode_list(&value, "").unwrap()).unwrap(),
            northbank()
        );
    }

    #[test]
    fn refuses_a_list_that_isnt_one() {
        let refusal = |change: fn(&mut Value)| {
            let mut value = northbank();
            change(&mut value);
            decode_list(&value, "").unwrap_err().0
        };
        assert_eq!(
            refusal(|v| drop(v.as_object_mut().unwrap().remove("baseAccess"))),
            "baseAccess: missing"
        );
        assert_eq!(
            refusal(|v| v["revision"] = json!(0)),
            "revision: less than 1"
        );
        assert_eq!(
            refusal(|v| v["expiresAt"] = json!("2026-02-30T00:00:00.000Z")),
            "expiresAt: not an instant"
        );
        assert_eq!(
            refusal(|v| v["people"][1]["role"] = json!("root")),
            "people[1].role: not one it knows"
        );
        assert_eq!(
            refusal(|v| v["teams"][0]["name"] = json!("")),
            "teams[0].name: not 1 to 200 characters long"
        );
        assert_eq!(
            refusal(|v| v["grants"][0]["principal"] =
                json!({ "kind": "team", "id": "act_00000000000000000000000000000004" })),
            "grants[0].principal.id: not a team id"
        );
        assert_eq!(
            refusal(|v| v["grants"][0]["principal"]["kind"] = json!("robot")),
            "grants[0].principal.kind: not a person, team or service account"
        );
        assert_eq!(
            refusal(|v| v["people"][0]["passkeys"] =
                json!([{ "credentialId": "short", "publicKey": "x".repeat(16) }])),
            "people[0].passkeys[0].credentialId: not in the form it takes"
        );
        assert_eq!(
            refusal(|v| v["people"][0]["passkeys"] =
                json!([{ "credentialId": "x".repeat(16), "publicKey": "short" }])),
            "people[0].passkeys[0].publicKey: not in the form it takes"
        );
        assert_eq!(
            refusal(|v| v["teams"][1]["defaultAccess"] = json!("own")),
            "teams[1].defaultAccess: not one it knows"
        );
        assert_eq!(
            refusal(|v| v["people"][1]["projectFunctions"] =
                json!([{ "project": "proj_1", "functions": [] }])),
            "people[1].projectFunctions[0].project: not a proj id"
        );
        assert_eq!(
            refusal(|v| v["grants"][0]["expiresAt"] = json!("tomorrow")),
            "grants[0].expiresAt: not an instant"
        );
        assert_eq!(refusal(|v| *v = json!([])), "not an object");
    }
}
