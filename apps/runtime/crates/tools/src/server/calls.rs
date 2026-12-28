//! What an agent's messages ask for, and its answer: what the server is, which tools the session has now, and a call of
//! one. A call goes on to its end though its agent leaves, as what it did can't be taken back by not hearing of it; one of
//! a tool that says so (`cancelWithRequest`) stops with it.

use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use althar_rt_store::redact::redact_credentials;
use althar_rules::json::Json;
use futures_util::FutureExt;
use futures_util::future::join_all;
use tokio_util::sync::CancellationToken;

use super::edge::VERSIONS;
use super::grants::Grant;
use super::rpc::{INTERNAL, Message, NO_METHOD, Request, failed, result};
use super::stream::{Answered, Replies};
use super::{Called, Host, Shared, params};
use crate::access::Access;
use crate::catalog::Tool;
use crate::failure::Failure;
use crate::guards::{Situation, refusal};
use crate::json::quoted;
use crate::listing::{Listing, offered};
use crate::reading;
use crate::registry::{Answer, Call, Handler};

/// What can be asked for here.
enum Asked {
    Initialize,
    Ping,
    List,
    Call,
}

fn asked(method: &str) -> Option<Asked> {
    Some(match method {
        "initialize" => Asked::Initialize,
        "ping" => Asked::Ping,
        "tools/list" => Asked::List,
        "tools/call" => Asked::Call,
        _ => return None,
    })
}

/// Whether a message is a client's first, read as one.
pub(super) fn begins(message: &Message) -> bool {
    matches!(message, Message::Request(request)
        if request.method == "initialize" && params::initialize(request.params.as_ref()).is_ok())
}

/// Answers a body's messages on one stream, each as it is ready; none where nothing in it asks for an answer.
pub(super) fn answer<H: Host>(
    shared: &Arc<Shared<H>>,
    grant: &Arc<Grant>,
    messages: Vec<Message>,
) -> Option<Answered> {
    // Each request, and whether one after it calls it off: its tool runs all the same, and its answer is never said.
    let mut requests: Vec<(Request, bool)> = Vec::new();
    for message in messages {
        match message {
            Message::Request(request) => requests.push((request, false)),
            Message::CallsOff(id) => {
                let under_way = (requests.iter_mut().rev())
                    .find(|(request, _)| request.id == id && asked(&request.method).is_some());
                if let Some((_, off)) = under_way {
                    *off = true;
                }
            }
            Message::Other => {}
        }
    }
    if requests.is_empty() {
        return None;
    }
    let (events, say, left) = Answered::events();
    let replies = Replies::to(say, requests.iter().map(|(request, _)| request.id.clone()));
    // Side by side in one task, each begun in its turn, as on the TypeScript's one thread: what needs no waiting for is
    // answered in the order it was asked, and of two with one id the first asked is the one heard.
    let here = shared.clone();
    let (shared, grant) = (shared.clone(), grant.clone());
    let work = async move {
        let each = requests.into_iter().map(|(request, off)| {
            let (shared, grant, replies, left) = (&shared, &grant, &replies, &left);
            async move {
                let id = request.id.clone();
                let said = one(shared, grant, request, left).await;
                if off {
                    // Its stream stays open, as the TypeScript's does, until its client leaves.
                    left.cancelled().await;
                } else {
                    replies.answer(&id, said);
                }
            }
        });
        join_all(each).await;
    };
    (here.background).run("an agent's requests of its tools", &here.calls, |_| work);
    Some(events)
}

/// One request's answer.
async fn one<H: Host>(
    shared: &Shared<H>,
    grant: &Grant,
    request: Request,
    left: &CancellationToken,
) -> String {
    let Request { id, method, params } = &request;
    let Some(asked) = asked(method) else {
        return failed(id, NO_METHOD, "Method not found");
    };
    if params::asks_for_a_task(params.as_ref()) {
        let why = format!("Server does not support task creation (required for {method})");
        return failed(id, INTERNAL, &why);
    }
    let params = params.as_ref();
    let said = match asked {
        Asked::Initialize => params::initialize(params).map(|version| begun(&version)),
        Asked::Ping => Ok("{}".to_owned()),
        Asked::List => match params::list(params) {
            Ok(()) => listed(shared, grant).await,
            Err(why) => Err(why),
        },
        Asked::Call => match params::call(params) {
            Ok((name, input)) => called(shared, grant, &name, input, left).await,
            Err(why) => Err(why),
        },
    };
    match said {
        Ok(said) => result(id, &said),
        Err(why) => failed(id, INTERNAL, &why),
    }
}

/// What the server is, in the version its client asked for, or the newest where that isn't spoken here.
fn begun(version: &str) -> String {
    let known = VERSIONS.into_iter().find(|known| *known == version);
    let version = known.unwrap_or(VERSIONS[0]);
    format!(
        r#"{{"protocolVersion":"{version}","capabilities":{{"tools":{{}}}},"serverInfo":{{"name":"althar","version":"1.0.0"}}}}"#
    )
}

/// A session in its turn now, and what it is at.
async fn now<H: Host>(shared: &Shared<H>, grant: &Grant) -> Result<(Access, Situation), Failure> {
    let access = in_turn(shared, grant).await?;
    let at = shared.host.situation(&access).await?;
    Ok((access, at))
}

async fn in_turn<H: Host>(shared: &Shared<H>, grant: &Grant) -> Result<Access, Failure> {
    let turn = shared.host.turn(&grant.access).await?;
    Ok(Access {
        turn: Some(turn),
        ..grant.access.clone()
    })
}

/// The tools the session may call now.
async fn listed<H: Host>(shared: &Shared<H>, grant: &Grant) -> Result<String, String> {
    let (access, at) = now(shared, grant).await.map_err(|why| why.message())?;
    let has_task = access.task_id.is_some();
    let tools = offered(shared.registry.catalog, access.role, has_task, &at)
        .filter(|tool| shared.registry.has(tool));
    serde_json::to_string(&Listing::of(tools)).map_err(|error| error.to_string())
}

fn texts(text: &str) -> String {
    format!(r#"{{"type":"text","text":{}}}"#, quoted(text))
}

fn refused(why: &str) -> String {
    format!(r#"{{"content":[{}],"isError":true}}"#, texts(why))
}

/// Calls a tool, and answers what it said or why it didn't do it.
async fn called<H: Host>(
    shared: &Shared<H>,
    grant: &Grant,
    name: &str,
    input: Json,
    left: &CancellationToken,
) -> Result<String, String> {
    let mut tools = shared.registry.catalog.of(grant.access.role);
    let asked = |tool: &&Tool| tool.name == name && shared.registry.has(tool);
    let Some(tool) = tools.find(asked) else {
        let why = format!("Althar has no tool called {name}.");
        return Ok(refused(&redact_credentials(&why)));
    };
    let (access, at) = now(shared, grant).await.map_err(|why| why.message())?;
    if let Some(why) = refusal(tool, access.role, access.task_id.is_some(), &at) {
        return Ok(refused(&redact_credentials(&why)));
    }
    let answered = run(shared, grant, tool, &input, left).await;
    let kept = if tool.private_input {
        Json::Object(std::iter::empty().collect())
    } else {
        input
    };
    let told = Called {
        access: grant.access.clone(),
        tool: tool.name.clone(),
        input: kept,
        error: answered.as_ref().err().cloned(),
    };
    shared.host.called(&told).await;
    Ok(match answered {
        Ok(Answer::Text(text)) => format!(r#"{{"content":[{}]}}"#, texts(&text)),
        Ok(Answer::Picture {
            text,
            data,
            mime_type,
        }) => format!(
            r#"{{"content":[{},{{"type":"image","data":{},"mimeType":{}}}]}}"#,
            texts(&text),
            quoted(&data),
            quoted(&mime_type)
        ),
        Err(why) => refused(&why),
    })
}

/// Runs a tool's call, stopped as its agent leaves where the tool says so: its answer, or what its agent is told.
async fn run<H: Host>(
    shared: &Shared<H>,
    grant: &Grant,
    tool: &Tool,
    input: &Json,
    left: &CancellationToken,
) -> Result<Answer, String> {
    let leaves = async {
        if tool.cancel_with_request {
            left.cancelled().await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::select! {
        biased;
        () = leaves => Err(Failure::Died(String::new()).told_before()),
        done = AssertUnwindSafe(does(shared, grant, tool, input)).catch_unwind() => {
            done.unwrap_or_else(|panic| Err(Failure::Died(said_of(&*panic)).told(tool)))
        }
    }
}

/// What a panic said.
fn said_of(panic: &(dyn Any + Send)) -> String {
    let text = (panic.downcast_ref::<&str>().map(|said| (*said).to_owned()))
        .or_else(|| panic.downcast_ref::<String>().cloned());
    text.unwrap_or_default()
}

async fn does<H: Host>(
    shared: &Shared<H>,
    grant: &Grant,
    tool: &Tool,
    input: &Json,
) -> Result<Answer, String> {
    if let Some(prepare) = &grant.prepare {
        prepare().await.map_err(|why| why.told_before())?;
    }
    let turn = in_turn(shared, grant).await;
    let access = turn.map_err(|why| why.told_before())?;
    let input = reading::read(shared.registry.catalog, tool, input)
        .map_err(|why| Failure::Refused(why).told(tool))?;
    let call = Call {
        input,
        access: access.clone(),
    };
    match shared.registry.handler(tool) {
        Some(Handler::Does(does)) => does(call).await.map_err(|why| why.told(tool)),
        Some(Handler::AskedFor(reads)) => {
            let action = reads(call).await.map_err(|why| why.told(tool))?;
            let done = shared.host.execute(&tool.name, &access, action).await;
            done.map(Answer::Text).map_err(|why| why.told_before())
        }
        None => Err(format!("Althar’s new runtime can’t do {} yet.", tool.name)),
    }
}
