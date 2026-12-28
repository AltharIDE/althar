//! What native Copilot makes of a listing of models, how it asks each kind of model, and what it reads in an answer
//! (`nativeVectors.test.ts`).

use std::sync::{Arc, Mutex};

use althar_agents::native::{
    CopilotResponse, Failed, Initiator, NativeMessage, NativeModel, NativeRequest, OfferedTool,
    copilot_failure, copilot_models, copilot_reply, copilot_request,
};
use althar_agents::web::NoReply;
use futures_util::stream;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{cases, held, text};

/// A request, saying what it hears to `said`.
fn request(of: &Value, said: &Arc<Mutex<Vec<String>>>) -> NativeRequest {
    let list = |name: &str| of.get(name).cloned().unwrap_or_else(|| json!([]));
    let messages = Vec::<NativeMessage>::deserialize(list("messages")).expect("messages");
    let said = Arc::clone(said);
    NativeRequest {
        model: NativeModel::deserialize(&of["model"]).expect("a model"),
        messages: messages.into_iter().map(Arc::new).collect(),
        tools: Vec::<OfferedTool>::deserialize(list("tools")).expect("tools"),
        initiator: Initiator::User,
        session_id: "session".to_owned(),
        effort: of["effort"].as_str().map(str::to_owned),
        purpose: None,
        on_text: Arc::new(move |text| said.lock().expect("held by no one").push(text.to_owned())),
    }
}

/// An answer whose body comes so many bytes at a time.
fn response(status: u16, kind: &str, body: &str, by: usize) -> CopilotResponse {
    let chunks = body.as_bytes().chunks(by);
    let chunks: Vec<_> = chunks
        .map(|chunk| Ok::<_, NoReply>(chunk.to_vec().into()))
        .collect();
    CopilotResponse {
        status,
        content_type: Some(kind.to_owned()),
        body: Some(Box::pin(stream::iter(chunks))),
    }
}

async fn made(case: &Value, by: usize) -> Value {
    let input = &case["input"];
    let failed = |Failed(why)| json!({ "failed": why });
    match text(input, "what") {
        "models" => json!(copilot_models(&input["listing"])),
        "request" => {
            let (path, body) = copilot_request(&request(&input["request"], &Arc::default()));
            json!({ "path": path, "body": althar_agents::json::stringify(&body) })
        }
        "refused" => {
            let status = input["status"].as_u64().expect("a status");
            let status = u16::try_from(status).expect("a status");
            failed(copilot_failure(response(status, "", text(input, "body"), by)).await)
        }
        _ => {
            let said = Arc::default();
            let model = json!({
                "id": "one", "name": "One", "context": 1, "output": 1, "images": true,
                "protocol": input["protocol"],
            });
            let request = request(&json!({ "model": model }), &said);
            let answer = response(200, text(input, "type"), text(input, "body"), by);
            let reply = copilot_reply(answer, &request).await;
            let reply = reply.map_or_else(failed, |reply| json!(reply));
            json!({ "said": *said.lock().expect("held by no one"), "reply": reply })
        }
    }
}

#[tokio::test]
async fn copilot_is_asked_and_read_the_same_however_its_answer_comes() {
    let all = cases(include_str!("../../vectors/native.json"));
    for by in [1, 2, 3, 7, 64, usize::MAX] {
        let mut each = Vec::new();
        for case in &all {
            each.push(made(case, by).await);
        }
        held(&all, each.into_iter());
    }
}
