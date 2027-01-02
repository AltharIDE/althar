//! An agent that says only which models it offers, as a case has it (packages/runtime/tests/support/saysModels.ts).

use althar_agents::connection::Transport;
use althar_agents::registry::Agent;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream};

/// What an agent is asked, and answers, until it is let go of.
const HELD: usize = 1 << 16;

fn error(code: i64, message: &str) -> Value {
    json!({ "error": { "code": code, "message": message } })
}

/// A choice between values, as a session's setting.
fn select(id: &str, category: &str, on: &Value, values: Vec<Value>) -> Value {
    json!({
        "id": id, "name": id, "category": category, "type": "select", "currentValue": on, "options": values,
    })
}

/// What the case has it say, and which model its session is on.
struct Says {
    model_option: String,
    effort_option: Option<String>,
    modes: Vec<Value>,
    says: Option<Value>,
    on: Value,
}

impl Says {
    fn models(&self) -> &[Value] {
        let models = self
            .says
            .as_ref()
            .and_then(|says| says["models"].as_array());
        models.map_or(&[], Vec::as_slice)
    }

    fn options(&self) -> Vec<Value> {
        let value = |one: &Value| {
            let mut value = json!({ "value": one["id"], "name": one["name"] });
            if let Some(description) = one.get("description") {
                value["description"] = description.clone();
            }
            value
        };
        let models = self.models().iter().map(value).collect();
        let mut options = Vec::new();
        if !self.on.is_null() {
            options.push(select(&self.model_option, "model", &self.on, models));
        }
        let now = self.models().iter().find(|one| one["id"] == self.on);
        let efforts = now.and_then(|now| now["efforts"].as_array());
        if let (Some(id), Some(efforts)) = (&self.effort_option, efforts) {
            let on = now.and_then(|now| now.get("effort"));
            let on = on.or_else(|| efforts.first()).cloned();
            let name = |effort: &Value| json!({ "value": effort, "name": effort });
            let efforts = efforts.iter().map(name).collect();
            options.push(select(
                id,
                "thought_level",
                &on.unwrap_or_default(),
                efforts,
            ));
        }
        options
    }

    fn answer(&mut self, asked: &Value) -> Value {
        match asked["method"].as_str().unwrap_or_default() {
            "initialize" => {
                let images = self
                    .says
                    .as_ref()
                    .is_some_and(|says| says["images"] == true);
                json!({ "result": {
                    "protocolVersion": 1,
                    "agentCapabilities": { "promptCapabilities": { "image": images } },
                } })
            }
            "session/new" => {
                let Some(says) = &self.says else {
                    return error(-32603, "No models here");
                };
                if let Some(fails) = says["fails"].as_str() {
                    return error(-32603, fails);
                }
                json!({ "result": {
                    "sessionId": "session-1",
                    "modes": { "currentModeId": self.modes[0]["id"], "availableModes": self.modes },
                    "configOptions": self.options(),
                } })
            }
            "session/set_config_option" => {
                let (option, value) = (&asked["params"]["configId"], &asked["params"]["value"]);
                if *option == json!(self.model_option) {
                    let known = self.models().iter().find(|one| one["id"] == *value);
                    if known.is_none_or(|known| known["refused"] == true) {
                        return error(-32602, "Not one of its models");
                    }
                    self.on = value.clone();
                }
                json!({ "result": { "configOptions": self.options() } })
            }
            _ => json!({ "result": {} }),
        }
    }
}

/// The agent, at the other end of two streams.
#[expect(
    clippy::disallowed_methods,
    reason = "the agent is another program, not the runtime's work"
)]
pub fn says_models(agent: &Agent, says: Option<Value>) -> Transport {
    let (input, hears) = tokio::io::duplex(HELD);
    let (speaks, output) = tokio::io::duplex(HELD);
    let first = says.as_ref().and_then(|says| {
        let on = says.get("on");
        on.cloned()
            .or_else(|| Some(says["models"][0]["id"].clone()))
    });
    let modes = [
        &agent.modes.ask,
        &agent.modes.read_only,
        &agent.modes.reader,
    ];
    let mut modes: Vec<&String> = modes.into_iter().flatten().collect();
    modes.dedup();
    let says = Says {
        model_option: agent.options.model.clone(),
        effort_option: agent.options.effort.clone(),
        modes: modes
            .iter()
            .map(|id| json!({ "id": id, "name": id }))
            .collect(),
        says,
        on: first.unwrap_or_default(),
    };
    tokio::spawn(answers(says, hears, speaks));
    Transport::InProcess {
        input: Box::new(input),
        output: Box::new(output),
    }
}

async fn answers(mut says: Says, hears: DuplexStream, mut speaks: DuplexStream) {
    let mut lines = BufReader::new(hears).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let asked: Value = serde_json::from_str(&line).unwrap();
        if asked.get("id").is_none() || asked.get("method").is_none() {
            continue;
        }
        let mut answer = says.answer(&asked);
        answer["jsonrpc"] = json!("2.0");
        answer["id"] = asked["id"].clone();
        if speaks
            .write_all(format!("{answer}\n").as_bytes())
            .await
            .is_err()
        {
            return;
        }
    }
}
