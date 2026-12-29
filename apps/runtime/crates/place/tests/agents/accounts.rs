//! An agent's accounts, step by step, and what its sign-ins and their endings come to (packages/runtime/tests/agents/
//! accounts/accountVectors.test.ts).

use std::sync::Arc;
use std::time::Duration;

use althar_agents::sign_in::SignInStatus;
use althar_agents::system::System;
use althar_rt_place::agents::accounts::copilot::{Clients, CopilotAccounts, CopilotParts};
use althar_rt_place::agents::accounts::ending::{Ending, ending_of, warned_of, warning};
use althar_rt_place::agents::accounts::sign_ins::{Turn, any_of, latest_refusals};
use althar_rt_place::agents::accounts::{Account, Accounts, Add, line_with};
use althar_rt_place::secrets::InMemory;
use althar_rt_store::ActError;
use althar_web::{Proxies, Web};
use serde_json::{Value, json};

use crate::support::{Ground, refusal, said, same, vectors};

const VECTORS: &str = include_str!("../vectors/accounts.json");

fn account_json(account: &Account) -> Value {
    let mut said = json!({
        "id": account.id,
        "agentId": account.agent_id,
        "name": account.name,
        "home": account.home,
        "position": account.position,
        "adoptedFrom": account.adopted_from,
    });
    if let Some(host) = &account.sign_in_host {
        said["signInHost"] = json!(host);
    }
    said
}

struct Taking {
    ground: Ground,
    accounts: Accounts,
}

impl Taking {
    async fn id(&self, at: &Value) -> String {
        let ids = self
            .ground
            .rows("SELECT id FROM agent_accounts ORDER BY rowid")
            .await;
        let at = usize::try_from(at.as_u64().unwrap()).unwrap();
        let id = ids.get(at).and_then(|row| row[0].as_str());
        id.unwrap_or("acc_missing").to_owned()
    }

    async fn take(&self, step: &Value) -> Result<Value, ActError> {
        let accounts = &self.accounts;
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let given = &step[1];
        Ok(match step[0].as_str().unwrap() {
            "of" => {
                let all = accounts.of(&text(given)).await?;
                all.iter().map(account_json).collect()
            }
            "add" => {
                let folder = given["folder"].as_str();
                let added = accounts.add(Add {
                    agent_id: text(&given["agentId"]),
                    name: text(&given["name"]),
                    folder: folder.map(|path| path.replace("$FOLDER", &self.ground.at())),
                });
                account_json(&added.await?)
            }
            "rename" => {
                let id = self.id(given).await;
                accounts.rename(&id, &text(&step[2])).await?;
                Value::Null
            }
            "remove" => {
                let id = self.id(given).await;
                accounts.remove(&id, step[2] == true).await?;
                Value::Null
            }
            "signOut" => {
                accounts.sign_out(&self.id(given).await).await?;
                Value::Null
            }
            "order" => {
                let mut ids = Vec::new();
                for at in step[2].as_array().unwrap() {
                    ids.push(self.id(at).await);
                }
                accounts.order(&text(given), ids).await?;
                Value::Null
            }
            "found" => {
                let found = accounts.found(&text(given)).await?;
                let one = |one: &althar_rt_place::agents::accounts::Found| json!({ "path": one.path, "name": one.name, "tool": one.tool });
                found.iter().map(one).collect()
            }
            "login" => {
                let id = self.id(given).await;
                json!(accounts.login(&id, step[2].as_str()).await?)
            }
            "env" => {
                let account = accounts.get(&self.id(given).await).await?;
                let env = accounts.env(&account);
                env.iter()
                    .map(|(name, value)| (name.to_owned(), json!(value)))
                    .collect::<serde_json::Map<_, _>>()
                    .into()
            }
            "prepare" => {
                let account = accounts.get(&self.id(given).await).await?;
                accounts.prepare(&account).await;
                Value::Null
            }
            "advance" => {
                let by = Duration::from_millis(given.as_u64().unwrap());
                self.ground.clock.advance(by).await;
                Value::Null
            }
            step => panic!("no step {step}"),
        })
    }
}

/// What is under a folder: each entry's path, and where a link goes.
fn tree(folder: &str, at: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(format!("{folder}/{at}")) else {
        return Vec::new();
    };
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.collect();
    names.sort();
    let one = |name: String| {
        let path = if at.is_empty() {
            name
        } else {
            format!("{at}/{name}")
        };
        let there = format!("{folder}/{path}");
        if let Ok(to) = std::fs::read_link(&there) {
            return vec![format!("{path} -> {}", to.to_str().unwrap())];
        }
        if std::fs::metadata(&there).unwrap().is_dir() {
            let mut all = vec![format!("{path}/")];
            all.extend(tree(folder, &path));
            return all;
        }
        vec![path]
    };
    names.into_iter().flat_map(one).collect()
}

pub fn copilot(ground: &Ground) -> CopilotAccounts {
    let web = Web::new(Proxies::default());
    CopilotAccounts::new(CopilotParts::over(
        &web,
        Arc::new(InMemory::default()),
        Clients::default(),
        "test",
        &ground.base.background,
        &ground.base.scope,
    ))
}

async fn steps(input: &Value) -> Value {
    let ground = Ground::of(&input["ground"]).await;
    let accounts = Accounts::new(ground.base.clone(), Arc::new(copilot(&ground)));
    let taking = Taking { ground, accounts };
    let mut each = Vec::new();
    for step in input["steps"].as_array().unwrap() {
        each.push(match taking.take(step).await {
            Ok(gave) => json!({ "gave": gave }),
            Err(error) => json!({ "refused": refusal(&error) }),
        });
    }
    let ground = &taking.ground;
    let at = ground.at();
    let all = json!({
        "steps": each,
        "rows": {
            "accounts": ground.rows("SELECT id, agent_id, name, home, position, adopted_from, removed_at, revision, created_at FROM agent_accounts ORDER BY rowid").await,
            "settings": ground.rows("SELECT key, value, updated_at FROM settings ORDER BY key").await,
            "facts": ground.rows("SELECT type, aggregate_id, aggregate_revision, payload, actor_id FROM record_events ORDER BY sequence").await,
            "principals": ground.rows("SELECT id, account_id FROM principals ORDER BY id").await,
            "feed": ground.rows("SELECT aggregate_type, aggregate_id, aggregate_revision FROM change_log ORDER BY cursor").await,
        },
        "tree": tree(&format!("{at}/accounts"), ""),
    });
    said(&all, &at)
}

fn status(word: &Value) -> SignInStatus {
    match word.as_str().unwrap() {
        "signed_in" => SignInStatus::SignedIn,
        "signed_out" => SignInStatus::SignedOut,
        _ => SignInStatus::Unknown,
    }
}

fn refusals(turns: &Value) -> Value {
    let turn = |turn: &Value| Turn {
        model: turn["model"].as_str().unwrap().to_owned(),
        ended_at: turn["endedAt"].as_str().unwrap().to_owned(),
        refused: turn["errorClass"] == "auth_required",
    };
    let turns: Vec<Turn> = turns.as_array().unwrap().iter().map(turn).collect();
    let provider = |model| str::split_once(model, '/').map(|(provider, _)| provider);
    let latest = latest_refusals(&turns, provider);
    latest
        .into_iter()
        .map(|one| json!([one.0, one.1]))
        .collect()
}

fn ending(input: &Value) -> Value {
    let (ends_at, now) = (input["endsAt"].as_str(), input["now"].as_i64().unwrap());
    let signed_out = input["signedOut"] == true;
    let warned = input.get("warned").map(Value::to_string);
    let warned = warned_of(warned.as_deref());
    let mut said = json!({});
    if let Some(ending) = ending_of(ends_at, now, signed_out) {
        said["ending"] = json!(match ending {
            Ending::Later => "later",
            Ending::At(stage) => stage.as_str(),
        });
    }
    if let Some(stage) = warning(ends_at, warned.as_ref(), now, signed_out) {
        said["warning"] = json!(stage.as_str());
    }
    said
}

#[tokio::test]
async fn does_with_accounts_as_the_typescript_does() {
    for (name, input, output) in vectors(VECTORS) {
        let mine = if input.get("steps").is_some() {
            steps(&input).await
        } else if let Some(statuses) = input["anyOf"].as_array() {
            let statuses: Vec<SignInStatus> = statuses.iter().map(status).collect();
            serde_json::to_value(any_of(&statuses)).unwrap()
        } else if input.get("turns").is_some() {
            refusals(&input["turns"])
        } else if input.get("now").is_some() {
            ending(&input)
        } else if let Some(platform) = input["platform"].as_str() {
            let system = match platform {
                "win32" => System::Windows,
                _ => System::Linux,
            };
            json!(line_with("CODEX_HOME", "/a b/it's", "codex login", system))
        } else {
            let warned = warned_of(input["value"].as_str());
            warned.map_or(Value::Null, |warned| {
                json!({ "endsAt": warned.ends_at, "dismissed": warned.dismissed.as_str() })
            })
        };
        same(&name, &mine, &output);
    }
}
