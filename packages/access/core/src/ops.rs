//! The rules as the homes' TypeScript calls them: one JSON request in, one JSON answer out, through `wasm.rs`. Indexed
//! lists are kept here by handle, so a home indexes a list once and asks of it on every call.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::authorize::{
    Actor, Index, Request, authorize, holds_seat, reach_of, teams_of, visible_projects,
};
use crate::canonical::canonical;
use crate::catalog::{CATALOG_VERSION, Permission};
use crate::decode::{
    Decoded, Malformed, array, boolean, field, inner, malformed, number, object, one_of, optional,
    string, whole,
};
use crate::list::{decode_list, person, project};
use crate::overlap::{FOLDER_DEPTH, Outline, Touch, overlaps};
use crate::roles::{ANY_TASK_FROM, OrganizationRole, ProjectAccess, TEAM_ADMIN};
use crate::setup::{decode_item, decode_own, resolve_setup};
use crate::sign::{BadKey, Expected, Key, sign, verify};
use crate::wakes::{
    AgentRef, DEFAULT_WAKE_LIMITS, Delivered, Message, OnRequest, Receiver, WakeLimits,
    decide_wake, may_on_request,
};

/// The indexed lists a caller holds, by handle. A freed handle's slot is used again.
#[derive(Default)]
pub struct Engine {
    indexes: Vec<Option<Index>>,
}

impl Engine {
    /// Answers one request: `{ "op": …, … }`. An error says what was wrong with the request, never with the rules.
    pub fn call(&mut self, request: &[u8]) -> Result<Value, String> {
        let request: Value =
            serde_json::from_slice(request).map_err(|error| format!("not JSON: {error}"))?;
        let map = object(&request, "").map_err(|e| e.0)?;
        let op = map.get("op").and_then(Value::as_str).ok_or("no op")?;
        self.run(op, map)
            .map_err(|Malformed(what)| format!("{op}: {what}"))
    }

    fn run(&mut self, op: &str, map: &Map<String, Value>) -> Decoded<Value> {
        let get = |key: &str| field(map, key, "");
        Ok(match op {
            "catalog" => catalog(),
            "decodeList" => to_json(&decode_list(get("list")?, "list")?),
            "index" => {
                let index = Index::new(decode_list(get("list")?, "list")?);
                let answer = json!({
                    "expiresAt": index.expires_at,
                    "list": to_json(&index.list),
                    "ancestry": index.ancestries(),
                });
                json!({ "handle": self.keep(index), "index": answer })
            }
            "drop" => {
                let handle = self.handle(map)?;
                self.indexes[handle] = None;
                Value::Null
            }
            "authorize" => {
                let index = self.index(map)?;
                to_json(&authorize(index, &request(get("request")?, "request")?))
            }
            "reach" => {
                let index = self.index(map)?;
                let reach = reach_of(
                    index,
                    &actor(get("actor")?, "actor")?,
                    &project(get("project")?, "project")?,
                    now(map)?,
                );
                to_json(&reach)
            }
            "visible" => {
                let index = self.index(map)?;
                to_json(&visible_projects(
                    index,
                    &actor(get("actor")?, "actor")?,
                    now(map)?,
                ))
            }
            "holdsSeat" => {
                let index = self.index(map)?;
                Value::Bool(holds_seat(
                    index,
                    &string(get("person")?, "person")?,
                    now(map)?,
                ))
            }
            "teamsOf" => {
                let index = self.index(map)?;
                to_json(&teams_of(index, &person(get("person")?, "person")?))
            }
            "resolveSetup" => {
                let index = self.index(map)?;
                let items = array(get("items")?, "items", decode_item)?;
                let own = decode_own(get("own")?, "own")?;
                to_json(&resolve_setup(
                    index,
                    &string(get("person")?, "person")?,
                    &string(get("project")?, "project")?,
                    &items,
                    &own,
                ))
            }
            "canonical" => Value::String(canonical(get("value")?)),
            "sign" => {
                let list = decode_list(get("list")?, "list")?;
                let key = object(get("key")?, "key")?;
                let text = |name: &str| string(field(key, name, "key")?, &inner("key", name));
                let (id, private_key, public_key) =
                    (text("id")?, text("privateKey")?, text("publicKey")?);
                match sign(
                    list,
                    &Key {
                        id: &id,
                        private_key: &private_key,
                        public_key: &public_key,
                    },
                ) {
                    Ok(signed) => to_json(&signed),
                    Err(BadKey::Id) => return malformed("key.id", "not a key id"),
                    Err(BadKey::Private) => {
                        return malformed("key.privateKey", "not 32 bytes of base64url");
                    }
                    Err(BadKey::Public) => {
                        return malformed("key.publicKey", "not the private key's public half");
                    }
                }
            }
            "verify" => {
                let expected = object(get("expected")?, "expected")?;
                let at = |name: &str| inner("expected", name);
                let keys = array(
                    field(expected, "keys", "expected")?,
                    &at("keys"),
                    |v, at| match v.as_array().map(Vec::as_slice) {
                        Some([id, key]) => Ok((string(id, at)?, string(key, at)?)),
                        _ => malformed(at, "not a key id and its key"),
                    },
                )?;
                let home = string(field(expected, "home", "expected")?, &at("home"))?;
                let organization = optional(expected, "organization")
                    .map(|v| string(v, &at("organization")))
                    .transpose()?;
                let revision = optional(expected, "revision")
                    .map(|v| number(v, &at("revision")))
                    .transpose()?;
                let expected = Expected {
                    home: &home,
                    organization: organization.as_deref(),
                    revision,
                    keys: &keys,
                    now: number(field(expected, "now", "expected")?, &at("now"))?,
                };
                match verify(get("input")?, &expected) {
                    Ok(list) => json!({ "ok": true, "list": to_json(&list) }),
                    Err(reason) => json!({ "ok": false, "reason": reason }),
                }
            }
            "overlaps" => {
                let depth = match optional(map, "folderDepth") {
                    Some(value) => {
                        usize::try_from(whole(value, "folderDepth", 0)?).unwrap_or(usize::MAX)
                    }
                    None => FOLDER_DEPTH,
                };
                to_json(&overlaps(
                    &outline(get("mine")?, "mine")?,
                    &array(get("others")?, "others", outline)?,
                    depth,
                ))
            }
            "decideWake" => {
                let limits = match optional(map, "limits") {
                    Some(value) => limits(value, "limits")?,
                    None => DEFAULT_WAKE_LIMITS,
                };
                let history = array(get("history")?, "history", delivered)?;
                to_json(&decide_wake(
                    &message(get("message")?, "message")?,
                    &history,
                    &receiver(get("receiver")?, "receiver")?,
                    &limits,
                ))
            }
            "mayOnRequest" => {
                let action = one_of(
                    get("action")?,
                    "action",
                    &[
                        ("answer", OnRequest::Answer),
                        ("share", OnRequest::Share),
                        ("agree_order", OnRequest::AgreeOrder),
                        ("change_work", OnRequest::ChangeWork),
                    ],
                )?;
                Value::Bool(may_on_request(
                    action,
                    boolean(get("agentsAgreeOrder")?, "agentsAgreeOrder")?,
                ))
            }
            _ => return malformed("op", "not one it knows"),
        })
    }

    fn keep(&mut self, index: Index) -> usize {
        match self.indexes.iter().position(Option::is_none) {
            Some(free) => {
                self.indexes[free] = Some(index);
                free
            }
            None => {
                self.indexes.push(Some(index));
                self.indexes.len() - 1
            }
        }
    }

    fn handle(&self, map: &Map<String, Value>) -> Decoded<usize> {
        let handle =
            usize::try_from(whole(field(map, "handle", "")?, "handle", 0)?).unwrap_or(usize::MAX);
        match self.indexes.get(handle) {
            Some(Some(_)) => Ok(handle),
            _ => malformed("handle", "not an index it holds"),
        }
    }

    fn index(&self, map: &Map<String, Value>) -> Decoded<&Index> {
        let handle = self.handle(map)?;
        self.indexes[handle]
            .as_ref()
            .map_or_else(|| malformed("handle", "not an index it holds"), Ok)
    }
}

fn to_json(value: &impl Serialize) -> Value {
    // What the rules answer is plain data: it always becomes JSON.
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn now(map: &Map<String, Value>) -> Decoded<f64> {
    number(field(map, "now", "")?, "now")
}

fn actor(value: &Value, at: &str) -> Decoded<Actor> {
    let map = object(value, at)?;
    let id = string(field(map, "id", at)?, &inner(at, "id"))?;
    match field(map, "kind", at)?.as_str() {
        Some("person") => Ok(Actor::Person(id)),
        Some("service_account") => Ok(Actor::ServiceAccount(id)),
        _ => malformed(&inner(at, "kind"), "not a person or service account"),
    }
}

fn request(value: &Value, at: &str) -> Decoded<Request> {
    let map = object(value, at)?;
    let name = string(field(map, "permission", at)?, &inner(at, "permission"))?;
    let Some(permission) = Permission::from_name(&name) else {
        return malformed(&inner(at, "permission"), "not a permission");
    };
    let text = |key: &str| {
        optional(map, key)
            .map(|v| string(v, &inner(at, key)))
            .transpose()
    };
    Ok(Request {
        actor: actor(field(map, "actor", at)?, &inner(at, "actor"))?,
        permission,
        project: text("project")?,
        team: text("team")?,
        task_owner: text("taskOwner")?,
        repositories: optional(map, "repositories")
            .map(|v| array(v, &inner(at, "repositories"), string))
            .transpose()?,
        now: number(field(map, "now", at)?, &inner(at, "now"))?,
    })
}

fn outline(value: &Value, at: &str) -> Decoded<Outline> {
    let map = object(value, at)?;
    Ok(Outline {
        task: string(field(map, "task", at)?, &inner(at, "task"))?,
        owner: string(field(map, "owner", at)?, &inner(at, "owner"))?,
        touches: array(
            field(map, "touches", at)?,
            &inner(at, "touches"),
            |v, at| {
                let map = object(v, at)?;
                Ok(Touch {
                    repository: string(field(map, "repository", at)?, &inner(at, "repository"))?,
                    paths: array(field(map, "paths", at)?, &inner(at, "paths"), string)?,
                })
            },
        )?,
    })
}

fn agent(value: &Value, at: &str) -> Decoded<AgentRef> {
    let map = object(value, at)?;
    Ok(AgentRef {
        person: string(field(map, "person", at)?, &inner(at, "person"))?,
        agent: string(field(map, "agent", at)?, &inner(at, "agent"))?,
    })
}

fn message(value: &Value, at: &str) -> Decoded<Message> {
    let map = object(value, at)?;
    Ok(Message {
        from: agent(field(map, "from", at)?, &inner(at, "from"))?,
        to: agent(field(map, "to", at)?, &inner(at, "to"))?,
        text: string(field(map, "text", at)?, &inner(at, "text"))?,
        hops: number(field(map, "hops", at)?, &inner(at, "hops"))?,
        at: number(field(map, "at", at)?, &inner(at, "at"))?,
    })
}

fn delivered(value: &Value, at: &str) -> Decoded<Delivered> {
    let map = object(value, at)?;
    Ok(Delivered {
        from_agent: string(field(map, "fromAgent", at)?, &inner(at, "fromAgent"))?,
        to_person: string(field(map, "toPerson", at)?, &inner(at, "toPerson"))?,
        text: string(field(map, "text", at)?, &inner(at, "text"))?,
        at: number(field(map, "at", at)?, &inner(at, "at"))?,
    })
}

fn receiver(value: &Value, at: &str) -> Decoded<Receiver> {
    let map = object(value, at)?;
    Ok(Receiver {
        muted: array(field(map, "muted", at)?, &inner(at, "muted"), string)?
            .into_iter()
            .collect::<HashSet<_>>(),
        cap_reached: boolean(field(map, "capReached", at)?, &inner(at, "capReached"))?,
    })
}

fn limits(value: &Value, at: &str) -> Decoded<WakeLimits> {
    let map = object(value, at)?;
    let get = |key: &str| number(field(map, key, at)?, &inner(at, key));
    Ok(WakeLimits {
        per_pair_per_hour: get("perPairPerHour")?,
        per_person_per_day: get("perPersonPerDay")?,
        max_hops: get("maxHops")?,
        max_length: get("maxLength")?,
        duplicate_window_ms: get("duplicateWindowMs")?,
    })
}

/// The catalog and the roles as data, for the TypeScript that names them (`packages/access/src/permissions`).
fn catalog() -> Value {
    let names =
        |permissions: &[Permission]| permissions.iter().map(|p| p.name()).collect::<Vec<_>>();
    let permissions: Vec<Value> = Permission::ALL
        .iter()
        .map(|permission| {
            let info = permission.info();
            let mut entry =
                json!({ "name": permission.name(), "scope": info.scope, "about": info.about });
            for (flag, on) in [
                ("qualified", info.qualified),
                ("writes", info.writes),
                ("word", info.word),
            ] {
                if on {
                    entry[flag] = Value::Bool(true);
                }
            }
            entry
        })
        .collect();
    let roles = |pick: fn(OrganizationRole) -> bool| {
        OrganizationRole::ALL
            .iter()
            .filter(|role| pick(**role))
            .map(|role| role.name())
            .collect::<Vec<_>>()
    };
    json!({
        "version": CATALOG_VERSION,
        "permissions": permissions,
        "organizationRoles": OrganizationRole::ALL.iter().map(|role| role.name()).collect::<Vec<_>>(),
        "projectAccessLevels": ProjectAccess::ALL.iter().map(|level| level.name()).collect::<Vec<_>>(),
        "organizationPermissions": OrganizationRole::ALL.iter().map(|role| (role.name().to_owned(), json!(names(role.permissions())))).collect::<Map<String, Value>>(),
        "seatRoles": roles(OrganizationRole::holds_seat),
        "projectAdminRoles": roles(OrganizationRole::admin_on_projects),
        "teamAdminPermissions": names(TEAM_ADMIN),
        "projectPermissions": ProjectAccess::ALL.iter().map(|level| (level.name().to_owned(), json!(names(level.permissions())))).collect::<Map<String, Value>>(),
        "anyTaskFrom": ANY_TASK_FROM.name(),
        "defaultWakeLimits": {
            "perPairPerHour": DEFAULT_WAKE_LIMITS.per_pair_per_hour,
            "perPersonPerDay": DEFAULT_WAKE_LIMITS.per_person_per_day,
            "maxHops": DEFAULT_WAKE_LIMITS.max_hops,
            "maxLength": DEFAULT_WAKE_LIMITS.max_length,
            "duplicateWindowMs": DEFAULT_WAKE_LIMITS.duplicate_window_ms,
        },
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Engine;
    use crate::list::fixtures::{id, northbank};

    fn call(engine: &mut Engine, request: serde_json::Value) -> Result<serde_json::Value, String> {
        engine.call(serde_json::to_string(&request).unwrap().as_bytes())
    }

    #[test]
    fn keeps_an_index_by_handle_until_its_dropped() {
        let mut engine = Engine::default();
        let indexed = call(&mut engine, json!({ "op": "index", "list": northbank() })).unwrap();
        let handle = indexed["handle"].clone();
        assert_eq!(indexed["index"]["expiresAt"], json!(1_764_241_200_000i64));
        assert_eq!(
            indexed["index"]["ancestry"][1],
            json!([id("team", 2), [id("team", 2), id("team", 1)]])
        );
        let ask = json!({ "op": "authorize", "handle": handle, "request": {
            "actor": { "kind": "person", "id": id("act", 2) }, "permission": "tasks.steer", "project": id("proj", 1), "now": 1_764_158_400_000i64 } });
        assert_eq!(
            call(&mut engine, ask.clone()).unwrap(),
            json!({ "allowed": false, "reason": "others_task" })
        );
        call(&mut engine, json!({ "op": "drop", "handle": handle })).unwrap();
        assert_eq!(
            call(&mut engine, ask).unwrap_err(),
            "authorize: handle: not an index it holds"
        );
        let again = call(&mut engine, json!({ "op": "index", "list": northbank() })).unwrap();
        assert_eq!(again["handle"], handle);
    }

    #[test]
    fn says_what_was_wrong_with_a_request() {
        let mut engine = Engine::default();
        assert_eq!(
            engine.call(b"{").unwrap_err().split(':').next(),
            Some("not JSON")
        );
        assert_eq!(
            call(&mut engine, json!({ "op": "fly" })).unwrap_err(),
            "fly: op: not one it knows"
        );
        assert_eq!(
            call(&mut engine, json!({ "op": "index", "list": {} })).unwrap_err(),
            "index: list.catalog: missing"
        );
        let indexed = call(&mut engine, json!({ "op": "index", "list": northbank() })).unwrap();
        let ask = json!({ "op": "authorize", "handle": indexed["handle"], "request": {
            "actor": { "kind": "person", "id": id("act", 2) }, "permission": "tasks.fly", "now": 0 } });
        assert_eq!(
            call(&mut engine, ask).unwrap_err(),
            "authorize: request.permission: not a permission"
        );
    }

    #[test]
    fn says_which_part_of_a_request_was_wrong_whatever_the_op() {
        let mut engine = Engine::default();
        let handle =
            call(&mut engine, json!({ "op": "index", "list": northbank() })).unwrap()["handle"]
                .clone();
        // The key RFC 8032 signs its first test vector with.
        let (private, public) = (
            "nWGxne_9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A",
            "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo",
        );
        let key = |id: &str, private: &str, public: &str| {
            let key = json!({ "id": id, "privateKey": private, "publicKey": public });
            json!({ "op": "sign", "list": northbank(), "key": key })
        };
        let expected = |change: serde_json::Value| {
            let mut expected = json!({ "keys": [], "home": id("home", 1), "now": 0 });
            for (name, value) in change.as_object().unwrap() {
                expected[name] = value.clone();
            }
            json!({ "op": "verify", "input": {}, "expected": expected })
        };
        let person = json!({ "kind": "person", "id": id("act", 2) });
        let message = json!({ "from": { "person": "ana", "agent": "a1" }, "to": { "person": "ben", "agent": "b1" },
                              "text": "When?", "hops": 1, "at": 0 });
        for (request, said) in [
            (key("key_1", private, public), "sign: key.id: not a key id"),
            (
                key(&id("key", 1), "short", public),
                "sign: key.privateKey: not 32 bytes of base64url",
            ),
            (
                key(&id("key", 1), private, private),
                "sign: key.publicKey: not the private key's public half",
            ),
            (
                expected(json!({ "keys": [[id("key", 1)]] })),
                "verify: expected.keys[0]: not a key id and its key",
            ),
            (
                expected(json!({ "organization": 1 })),
                "verify: expected.organization: not a string",
            ),
            (
                expected(json!({ "revision": "7" })),
                "verify: expected.revision: not a number",
            ),
            (
                json!({ "op": "reach", "handle": handle, "actor": { "kind": "robot", "id": "r" },
                        "project": { "id": id("proj", 1), "team": null, "private": false }, "now": 0 }),
                "reach: actor.kind: not a person or service account",
            ),
            (
                json!({ "op": "authorize", "handle": handle, "request": {
                    "actor": person, "permission": "tasks.run", "repositories": "all", "now": 0 } }),
                "authorize: request.repositories: not a list",
            ),
            (
                json!({ "op": "overlaps", "others": [],
                        "mine": { "task": "t1", "owner": "ana", "touches": [{ "repository": "api" }] } }),
                "overlaps: mine.touches[0].paths: missing",
            ),
            (
                json!({ "op": "mayOnRequest", "action": "insist", "agentsAgreeOrder": true }),
                "mayOnRequest: action: not one it knows",
            ),
            (
                json!({ "op": "drop", "handle": 1.5 }),
                "drop: handle: not a whole number",
            ),
        ] {
            assert_eq!(call(&mut engine, request).unwrap_err(), said);
        }
        // Wakes decided without limits of the caller's own go by the defaults.
        let wake = json!({ "op": "decideWake", "message": message, "history": [],
                           "receiver": { "muted": [], "capReached": false } });
        assert_eq!(
            call(&mut engine, wake).unwrap(),
            json!({ "deliver": "wake" })
        );
    }

    #[test]
    fn names_the_catalog_for_typescript() {
        let catalog = call(&mut Engine::default(), json!({ "op": "catalog" })).unwrap();
        assert_eq!(
            catalog["permissions"][2],
            json!({ "name": "org.delete", "scope": "organization", "about": "Delete or transfer the organization", "word": true })
        );
        assert_eq!(
            catalog["projectPermissions"]["view"],
            json!(["project.view", "project.comment"])
        );
        assert_eq!(catalog["seatRoles"], json!(["owner", "admin", "member"]));
    }
}
