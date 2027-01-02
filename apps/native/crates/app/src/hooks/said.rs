//! `say <words> <ms>`: the agent of the conversation on show says that many words, one more each `ms`, heard as the
//! workspace streams them and answered once the last is: what a thread costs while words come in, at a pace that doesn't
//! hang on an agent. They land as no item, so the thread lets go of them as it next hides.

use std::time::Duration;

use althar_contract::HeardLiveLaneEvent;
use althar_window::views::WindowView;
use gpui_kit::{AsyncApp, Entity};
use serde_json::{Value, json};

/// How many words a paragraph has.
const PARAGRAPH: usize = 60;
const WORDS: [&str; 12] = [
    "the", "checkout", "now", "retries", "each", "call", "twice", "and", "says", "why", "it",
    "waited",
];

pub(super) async fn say(
    count: usize,
    every: u64,
    view: &Entity<WindowView>,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let at = cx.update(|cx| {
        let window = view.read(cx);
        let thread = window.shown_thread()?.read(cx).thread_id().to_owned();
        Some((window.live()?.read(cx).workspace().clone(), thread))
    });
    let (workspace, thread) = at.ok_or("no task's conversation is on show")?;
    let mut text = String::new();
    for word in 0..count {
        text.push_str(match word {
            0 => "",
            _ if word % PARAGRAPH == 0 => "\n\n",
            _ => " ",
        });
        text.push_str(WORDS[word % WORDS.len()]);
        let heard: HeardLiveLaneEvent = serde_json::from_value(json!({
            "_tag": "Streaming", "threadId": thread, "itemId": "said-by-the-driver", "kind": "agent_message",
            "agentId": "claude-code", "sequence": 1_000_000_000, "text": text,
        }))
        .map_err(|failed| failed.to_string())?;
        cx.update(|_| workspace.live().heard(&heard));
        cx.background_executor()
            .timer(Duration::from_millis(every))
            .await;
    }
    Ok(json!({ "words": count }))
}
