//! A conversation too long for its model, summed up by the model itself. Althar's instructions stay, and so does the
//! person's newest message with all that followed it: a call is never parted from its answer.

use std::sync::Arc;

use althar_kit::js;
use serde::Serialize;

use super::session::Session;
use super::{
    Content, Failed, Initiator, NativeMessage, NativeModel, NativeProvider, NativeRequest, Purpose,
    Role,
};
use crate::json::stringify;

const ASKED: &str = "Summarize this work so the next turn can continue. Keep the goal, decisions, changed paths, tool results, tests, refusals, and remaining tasks. Return only the summary; perform no actions.";

/// What an image counts for, in JavaScript's units.
const IMAGE: usize = 4096;

/// The fewest messages that are summed up unasked.
const FEWEST: usize = 6;

fn written(value: Option<impl Serialize>) -> usize {
    // `[]` or `{}` where there is none.
    value.map_or(2, |value| {
        js::length(&stringify(&serde_json::to_value(value).unwrap_or_default()))
    })
}

/// About how long a conversation is, in JavaScript's units.
#[expect(
    clippy::cast_precision_loss,
    reason = "a conversation is never that long"
)]
pub(super) fn estimated_size(messages: &[Arc<NativeMessage>]) -> f64 {
    let sizes = messages.iter().map(|message| {
        let content = match &message.content {
            Content::Text(text) => js::length(text),
            Content::Parts(parts) => {
                let parts = parts
                    .iter()
                    .map(|part| part.text().map_or(IMAGE, js::length));
                parts.sum()
            }
        };
        content + written(message.tools.as_ref()) + written(message.continuation.as_ref())
    });
    sizes.sum::<usize>() as f64
}

/// Sums a conversation up where it is too long for its model, or where the person asks (`asked`).
pub(super) async fn compact(
    session: &Session,
    provider: &dyn NativeProvider,
    model: &NativeModel,
    asked: bool,
) -> Result<(), Failed> {
    let mut messages = session.messages();
    if asked {
        if messages.len() <= 2 {
            return Ok(());
        }
    } else if messages.len() < FEWEST || estimated_size(&messages) < model.context * 2.5 {
        return Ok(());
    }
    let latest = if asked {
        messages.len()
    } else {
        let last = messages
            .iter()
            .rposition(|message| message.role == Role::User);
        last.unwrap_or_default()
    };
    if latest <= 1 {
        return Err(Failed::new(
            "Context window is full. Start a new conversation with a smaller prompt.",
        ));
    }
    messages.truncate(latest);
    let ask = NativeMessage::new(Role::User, Content::Text(ASKED.to_owned()));
    messages.push(Arc::new(ask));
    let summary = provider.complete(NativeRequest {
        model: model.clone(),
        messages,
        tools: Vec::new(),
        initiator: Initiator::Agent,
        session_id: session.id.clone(),
        effort: None,
        purpose: Some(Purpose::Compaction),
        on_text: Arc::new(|_| {}),
    });
    let summary = summary.await?.text;
    if js::trim(&summary).is_empty() {
        return Err(Failed::new(
            "Context compaction returned no summary. Start a new conversation.",
        ));
    }
    let kept = Content::Text(format!("Work so far (summary):\n{summary}"));
    session.replace(1, latest, NativeMessage::new(Role::Assistant, kept));
    Ok(())
}
